import { ApiError } from "../../api/errors";
import { copyText } from "$lib/copyText";
import { page } from "$app/state";
import { botTopicView, openBotView } from "./topicRoute";
import { createBotTopicDetail } from "./botTopicDetail.svelte";
import { setBotTodo } from "./botTodos.svelte";
import { onDestroy, onMount, tick } from "svelte";
import { toast } from "svelte-sonner";
import { BotTimeline } from "$lib/botTimeline.svelte";
import { useDeviceRuntime } from "../../device/context";
import { openBotChatStream } from "../../services/botChatStream";
import { quotedMessage, type BotQuote } from "$lib/botQuote";
import { isImagePath } from "$lib/downloads/localFilePath";
import { createQuoteDraft } from "$lib/botQuoteDraft";
import { translate } from "$lib/i18n";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import type { BotTopicSummary, WorkflowListItemView } from "../../api/types";
import { createWorkflowReferenceDraft } from "../workflows/referenceDraft.svelte";
export function createBotChat(botId: string) {
  const device = useDeviceRuntime();
  const view = $derived(botTopicView(page.url.searchParams));
  const detail = createBotTopicDetail(device, botId, () => view.topic);
  const scope = $derived(view.topic ? `${botId}:topic:${view.topic}` : botId);
  const draftId = $derived(`bot:${scope}`);
  const workflowDraft = $derived(createWorkflowReferenceDraft(device.id, draftId));

  const timeline = new BotTimeline(device, botId);
  let renaming = $state.raw<BotTopicSummary | null>(null);
  function invalidateTopicViews() {
    return Promise.all(
      ["bot-topics", "bot-todos", "bot-message-search", "bot-message-context"].map((key) =>
        device.queryClient.invalidateQueries({ queryKey: [key, botId] }),
      ),
    );
  }
  async function updateTopic(
    topic: BotTopicSummary,
    patch: Partial<Pick<BotTopicSummary, "title" | "status" | "pinned">>,
  ) {
    try {
      const { topic: updated } = await device.api.updateBotTopic(botId, topic.id, patch);
      if (updated.status === "archived") {
        detail.updateActivity(topic.id, { work_status: updated.work_status });
        delete queuedMessages[topic.id];
      }
      timeline.refresh(true);
      await invalidateTopicViews();
      if (patch.status === "archived")
        toast.success(translate("botTopics.didArchive", { title: updated.title }), {
          duration: 5000,
          description: updated.open_todo_count
            ? translate("botTopics.remaining", { n: updated.open_todo_count })
            : undefined,
          action: {
            label: translate("botTopics.undo"),
            onClick: () => void updateTopic(updated, { status: "open" }),
          },
        });
      else if (patch.status === "open") {
        toast(translate("botTopics.reopened", { title: updated.title }));
        await tick();
        if (view.topic === topic.id) composer?.focusInput();
      } else if (patch.title) toast(translate("botTopics.renamed", { title: updated.title }));
      else
        toast(
          translate(
            updated.pinned
              ? updated.status === "archived"
                ? "botTopics.pinnedArchived"
                : "botTopics.pinned"
              : "botTopics.unpinned",
          ),
        );
      return true;
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
      return false;
    }
  }
  let drafts = $state<Record<string, string>>({});
  let typing = $state(false);
  let retrying = $state<string[]>([]);
  let feed = $state.raw<{ scrollToEntry(id: string): void; followSend(): void }>();
  let composer = $state.raw<{ focusInput(): void; submit(): boolean }>();
  const quotes = new Map<string, ReturnType<typeof createQuoteDraft>>();
  const quoteDraft = $derived.by(() => {
    let saved = quotes.get(scope);
    if (!saved) {
      saved = createQuoteDraft(device.id, scope);
      quotes.set(scope, saved);
    }
    return saved;
  });
  const quote = $derived(quoteDraft.current);
  let highlighted = $state<string | null>(null);
  // The attached file to mark within the highlighted message.
  let highlightedPath = $state<string | null>(null);
  let jumping = $state<string | null>(null);
  let missingQuotes = $state<string[]>([]);
  let actionError = $state<{ scope: string; message: string; retry: () => void } | null>(null);
  let retryErrors = $state<Record<string, string>>({});
  let queuedMessages = $state<Record<string, string>>({});
  let highlightTimer: ReturnType<typeof setTimeout> | undefined;
  const actionToastId = "bot-action-error";
  onDestroy(() => {
    clearTimeout(highlightTimer);
    toast.dismiss(actionToastId);
  });

  function showActionError(failure: unknown, retry: (event: MouseEvent) => void, origin = scope) {
    const message = failure instanceof Error ? failure.message : String(failure);
    if (isMobileShell()) {
      actionError = {
        scope: origin,
        message: translate("bots.sendFailedDetail", { reason: message }),
        retry: () => retry(new MouseEvent("click")),
      };
      return;
    }
    toast.error(message, {
      id: actionToastId,
      duration: 6000,
      important: true,
      action:
        origin === scope
          ? {
              label: translate("common.retry"),
              onClick: (event) => {
                if (origin === scope) retry(event);
              },
            }
          : undefined,
    });
  }

  function setQuote(next: BotQuote | null) {
    quoteDraft.current = next;
  }

  async function addQuote(next: BotQuote) {
    if (view.mode === "list" || detail.topic?.status === "archived") await openBotView(botId);
    setQuote(next);
    await tick();
    composer?.focusInput();
  }

  async function addWorkflowReference(
    workflow: Pick<WorkflowListItemView, "workflow_id" | "title">,
  ) {
    if (view.mode === "list" || detail.topic?.status === "archived") await openBotView(botId);
    workflowDraft.add(workflow);
    await tick();
    composer?.focusInput();
  }

  async function jumpTo(id: string, path: string | null = null) {
    if (jumping) return;
    jumping = id;
    try {
      const found = await timeline.reveal(id);
      if (timeline.signal.aborted) return;
      if (!found) {
        const context = await device.api
          .getBotMessageContext(botId, id, timeline.signal)
          .catch((error) => {
            if (error instanceof ApiError && error.status === 404) return null;
            throw error;
          });
        if (timeline.signal.aborted) return;
        const topic = context?.messages.find((message) => message.id === id)?.topics?.[0];
        if (topic) {
          await openBotView(botId, { topic: topic.id, message: id });
          return;
        }
        missingQuotes = [...missingQuotes, id];
        if (!isMobileShell()) toast.error(translate("bots.quoteMissing"), { duration: 6000 });
        return;
      }
      if (view.mode !== "stream") {
        await openBotView(botId);
      }
      await tick();
      if (timeline.signal.aborted) return;
      feed?.scrollToEntry(id);
      highlighted = id;
      highlightedPath = path;
      clearTimeout(highlightTimer);
      highlightTimer = setTimeout(() => {
        highlighted = highlightedPath = null;
      }, 2000);
    } catch (failure) {
      if (timeline.signal.aborted) return;
      toast.error(failure instanceof Error ? failure.message : String(failure), { duration: 6000 });
    } finally {
      jumping = null;
    }
  }

  onMount(() => {
    const stream = openBotChatStream(
      device,
      botId,
      (update) => {
        if (update.type === "topic_activity") {
          detail.updateActivity(update.topic_id, { work_status: update.work_status });
          if (update.work_status.kind === "idle") delete queuedMessages[update.topic_id];
          return;
        }
        if (update.type === "topic_no_reply") {
          detail.updateActivity(update.topic_id, { no_reply_message_id: update.message_id });
          return;
        }
        if (
          update.type !== "topic_changed" &&
          !(update.type === "message" && update.message.topics?.length)
        )
          typing = update.type === "typing";
        if (update.type === "reset") {
          queuedMessages = {};
          void device.queryClient.cancelQueries({ queryKey: ["bot-topics", botId] });
        }
        if (update.type === "message") {
          for (const [target, id] of Object.entries(queuedMessages)) {
            if (update.message.id === id) delete queuedMessages[target];
          }
        }
        if (update.type === "topic_changed" || update.type === "reset") {
          void invalidateTopicViews();
        } else if (update.type !== "typing") {
          if (
            update.type === "changed" ||
            (update.type === "message" && update.message.topics?.length)
          )
            void device.queryClient.invalidateQueries({ queryKey: ["bot-topics", botId] });
          void device.queryClient.invalidateQueries({ queryKey: ["bot-message-context", botId] });
          void device.queryClient.invalidateQueries({ queryKey: ["bot-todos", botId] });
        }
        if (update.type === "message") {
          timeline.message(update.message);
          if (view.topic && update.message.topics?.some((topic) => topic.id === view.topic))
            detail.received(view.topic, update.message);
        } else if (update.type === "topic_changed") timeline.refresh(true);
        else if (update.type === "changed" || update.type === "reset")
          timeline.refresh(update.type === "reset");
      },
      () => {
        typing = false;
      },
    );
    const resume = () => {
      if (!document.hidden) timeline.refresh(true);
    };
    document.addEventListener("visibilitychange", resume);
    window.addEventListener("online", resume);
    let first = true;
    const unsubscribe = device.connection.sseStatus.subscribe((status) => {
      if (first || status === "open") timeline.refresh(!first);
      first = false;
    });
    return () => {
      unsubscribe();
      stream();
      timeline.destroy();
      document.removeEventListener("visibilitychange", resume);
      window.removeEventListener("online", resume);
    };
  });
  function showDelivery(
    message: Awaited<ReturnType<typeof device.api.sendBotMessage>>,
    topicId?: string,
  ) {
    if (topicId || message.topics?.length) timeline.message(message);
    else if (message.delivery === "accepted") timeline.optimisticMessage(message);
    else timeline.message(message);
    if (message.delivery === "queued") {
      if (isMobileShell()) queuedMessages[topicId ?? botId] = message.id;
      else toast.info(translate("bots.queuedAfterTurn"));
    }
  }
  let exclusiveOperation: Promise<void> | null = null;
  async function deliver(content: string, sentQuote: BotQuote | null, topicId?: string) {
    feed?.followSend();
    const body = sentQuote ? quotedMessage(sentQuote, content) : content;
    const message = topicId
      ? await device.api.sendBotMessage(botId, body, topicId)
      : await device.api.sendBotMessage(botId, body);
    showDelivery(message, topicId);
    if (topicId) {
      detail.received(topicId, message);
      void device.queryClient.invalidateQueries({ queryKey: ["bot-topics", botId] });
    }
    if (sentQuote && message.status === "failed") throw new Error(translate("bots.sendFailed"));
  }
  // The composer and a todo's reply box both send through here, so a reply matches quoting first and sending from the composer.
  async function post(content: string, sentQuote: BotQuote | null) {
    toast.dismiss(actionToastId);
    actionError = null;
    const topic = detail.topic?.status === "archived" ? null : view.topic;
    if (!topic) await exclusiveOperation?.catch(() => undefined);
    await deliver(content, sentQuote, topic ?? undefined);
  }

  const latestReply = $derived(timeline.entries.findLast((row) => row.kind === "bot_reply"));
  const latestOutcome = $derived(
    timeline.entries.findLast((row) => row.kind === "bot_reply" || row.kind === "bot.no_reply"),
  );
  const activeNoReplyId = $derived(
    latestOutcome?.kind === "bot.no_reply" ? latestOutcome.id : null,
  );
  const noReplyRetry = $derived.by(() => {
    const noticeIndex = timeline.entries.findIndex((row) => row.id === activeNoReplyId);
    if (noticeIndex < 0) return { message: undefined, retried: false };
    const message = timeline.entries
      .slice(0, noticeIndex)
      .findLast((row) => row.kind === "user_input");
    const userMessage = message?.kind === "user_input" ? message : undefined;
    const retried =
      userMessage !== undefined &&
      timeline.entries
        .slice(noticeIndex + 1)
        .some((row) => row.kind === "user_input" && row.content === userMessage.content);
    return { message: userMessage, retried };
  });
  let retriedNoticeId = $state<string | null>(null);
  let reloading = $state(false);
  function showReloadError(error: unknown) {
    toast.error(error instanceof Error ? error.message : String(error), { duration: 6000 });
  }
  async function reload() {
    if (reloading) return;
    reloading = true;
    const operation = device.api.reloadBot(botId);
    exclusiveOperation = operation;
    try {
      await operation;
      if (drafts[scope]?.trim() === "/reload") drafts[scope] = "";
      toast.success(translate("bots.reloadReady"));
    } catch (error) {
      showReloadError(error);
    } finally {
      if (exclusiveOperation === operation) exclusiveOperation = null;
      reloading = false;
    }
  }

  async function retryNoReply() {
    const { message, retried } = noReplyRetry;
    const noticeId = activeNoReplyId;
    if (reloading || retried || !message || !noticeId) return;
    reloading = true;
    const operation = (async () => {
      await device.api.reloadBot(botId);
      await deliver(message.content, null);
      retriedNoticeId = noticeId;
    })();
    exclusiveOperation = operation;
    try {
      await operation;
    } catch (error) {
      showReloadError(error);
    } finally {
      if (exclusiveOperation === operation) exclusiveOperation = null;
      reloading = false;
    }
  }

  async function send(content: string): Promise<boolean> {
    const sentScope = scope;
    const sentQuoteDraft = quoteDraft;
    const text = drafts[sentScope] ?? "";
    const sentQuote = quote;
    drafts[sentScope] = "";
    try {
      await post(content, sentQuote);
      if (sentQuoteDraft.current === sentQuote) sentQuoteDraft.current = null;
      return true;
    } catch (failure) {
      drafts[sentScope] = [text, drafts[sentScope]].filter(Boolean).join("\n\n");
      showActionError(
        failure,
        (event) => {
          if (!composer?.submit()) event.preventDefault();
        },
        sentScope,
      );
      timeline.refresh();
      return false;
    }
  }

  async function replyTodo(todo: BotQuote, text: string, retry: () => boolean): Promise<boolean> {
    const origin = scope;
    try {
      await post(text, todo);
      return true;
    } catch (failure) {
      showActionError(
        failure,
        (event) => {
          if (!retry()) event.preventDefault();
        },
        origin,
      );
      timeline.refresh();
      return false;
    }
  }

  function quoteImage(value: BotQuote) {
    const sessionId = timeline.fileLinkSession?.session_id;
    return value.kind === "file" && sessionId && isImagePath(value.path)
      ? { sessionId, path: value.path }
      : null;
  }

  function quoteSpeaker(value: BotQuote) {
    return value.kind === "message" && value.speaker === "User"
      ? translate("bots.you")
      : (timeline.bot?.name ?? "");
  }

  async function changeTodo(id: string, open: boolean) {
    await setBotTodo(
      device,
      botId,
      id,
      open,
      (message) => timeline.message(message),
      () => timeline.refresh(),
    );
  }

  async function retry(id: string, topicId?: string) {
    if (retrying.includes(id)) return;
    if (!topicId && detail.entries.some((entry) => entry.id === id && entry.membership === "reply"))
      topicId = view.topic ?? undefined;
    retrying = [...retrying, id];
    retryErrors = Object.fromEntries(Object.entries(retryErrors).filter(([key]) => key !== id));
    toast.dismiss(actionToastId);
    try {
      showDelivery(await device.api.retryBotMessage(botId, id), topicId);
      if (topicId) await device.queryClient.invalidateQueries({ queryKey: ["bot-topics", botId] });
    } catch (failure) {
      if (isMobileShell())
        retryErrors = {
          ...retryErrors,
          [id]: failure instanceof Error ? failure.message : String(failure),
        };
      else
        showActionError(failure, () => {
          if (!retrying.includes(id)) void retry(id, topicId);
        });
      timeline.refresh();
    } finally {
      retrying = retrying.filter((messageId) => messageId !== id);
    }
  }
  return {
    botId,
    timeline,
    updateTopic,
    get renaming() {
      return renaming;
    },
    rename(topic: BotTopicSummary | null) {
      renaming = topic;
    },
    detail,
    get view() {
      return view;
    },
    get draftId() {
      return draftId;
    },
    get draft() {
      return drafts[scope] ?? "";
    },
    get workStatus() {
      return view.topic
        ? (detail.topic?.work_status ?? { kind: "idle" as const })
        : timeline.status;
    },
    get typing() {
      return !view.topic && typing;
    },
    get retrying() {
      return retrying;
    },
    get quote() {
      return quote;
    },
    get highlighted() {
      return highlighted;
    },
    get highlightedPath() {
      return highlightedPath;
    },
    get jumping() {
      return jumping;
    },
    get missingQuotes() {
      return missingQuotes;
    },
    get activeNoReplyId() {
      return activeNoReplyId;
    },
    get latestReply() {
      return latestReply;
    },
    get noReplyRetried() {
      return noReplyRetry.retried || retriedNoticeId === activeNoReplyId;
    },
    get reloading() {
      return !view.topic && reloading;
    },
    get canRetryNoReply() {
      return noReplyRetry.message !== undefined && !noReplyRetry.retried;
    },
    get actionError() {
      return actionError?.scope === scope ? actionError : null;
    },
    get retryErrors() {
      return retryErrors;
    },
    get queued() {
      return !!queuedMessages[view.topic ?? botId];
    },
    dismissActionError() {
      actionError = null;
    },
    set draft(value: string) {
      if (actionError && value !== drafts[scope]) actionError = null;
      drafts[scope] = value;
    },
    get feed() {
      return feed;
    },
    set feed(value: typeof feed) {
      feed = value;
    },
    get composer() {
      return composer;
    },
    set composer(value: typeof composer) {
      composer = value;
    },
    async copyTopicLink(id = view.topic) {
      if (!id) return;
      const url = new URL(page.url);
      url.search = new URLSearchParams({ topic: id }).toString();
      if (await copyText(url.href)) toast.success(translate("common.copied"));
      else toast.error(translate("files.copyFailed"));
    },
    jumpTo,
    addQuote,
    addWorkflowReference,
    setQuote,
    retry,
    quoteImage,
    quoteSpeaker,
    changeTodo,
    post,
    replyTodo,
    send,
    reload,
    retryNoReply,
  };
}
export type BotChatController = ReturnType<typeof createBotChat>;
