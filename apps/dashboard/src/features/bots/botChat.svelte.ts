import { isAbortError } from "../../api/client";
import { ApiError } from "../../api/errors";
import { createTopicCommands } from "./topicCommands.svelte";
import { page } from "$app/state";
import { botTopicView, openBotView } from "./topicRoute";
import { createInfiniteQuery } from "@tanstack/svelte-query";
import { createBotTopicDetail, topicListOptions } from "./botTopicDetail.svelte";
import { setBotTodo } from "./botTodos.svelte";
import { onDestroy, onMount, tick } from "svelte";
import { toast } from "svelte-sonner";
import { BotTimeline } from "$lib/botTimeline.svelte";
import { useDeviceRuntime } from "../../device/context";
import { openBotChatStream } from "../../services/botChatStream";
import { quotedMessage, type BotQuote } from "$lib/botQuote";
import { isImagePath } from "$lib/downloads/localFilePath";
import { createQuoteDraft } from "$lib/botQuoteDraft";
import { translate, type Translator } from "$lib/i18n";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import type { BotMessage, WorkflowListItemView } from "../../api/types";
import { createWorkflowReferenceDraft } from "../workflows/referenceDraft.svelte";
export function createBotChat(botId: string) {
  const device = useDeviceRuntime();
  const view = $derived(botTopicView(page.url.searchParams));
  const detail = createBotTopicDetail(device, botId, () => view.topic);
  const openTopics = createInfiniteQuery(
    () => ({ ...topicListOptions(device, botId, "open"), enabled: view.mode === "stream" }),
    () => device.queryClient,
  );
  $effect(() => {
    if (
      view.mode === "stream" &&
      openTopics.isSuccess &&
      openTopics.hasNextPage &&
      !openTopics.isFetching
    )
      void openTopics.fetchNextPage();
  });
  const topics = $derived(openTopics.data?.pages.flatMap((page) => page.topics) ?? []);
  let focusTopicId = $state<string | null>(null);
  async function createTopic(title: string) {
    const { topic } = await device.api.createBotTopic(botId, { title });
    void device.queryClient.invalidateQueries({ queryKey: ["bot-topics", botId] });
    focusTopicId = topic.id;
    return topic.id;
  }
  const scope = $derived(view.topic ? `${botId}:topic:${view.topic}` : botId);
  const draftId = $derived(`bot:${scope}`);
  const workflowDraft = $derived(createWorkflowReferenceDraft(device.id, draftId));

  const timeline = new BotTimeline(device, botId);
  const commands = createTopicCommands(
    device,
    botId,
    () => page.url.pathname,
    (updated) => {
      if (updated.status === "archived") {
        detail.updateActivity(updated.id, { work_status: updated.work_status });
        delete queuedMessages[updated.id];
      }
      timeline.refresh(true);
    },
    (id) => {
      if (view.topic === id) composer?.focusInput();
    },
  );
  let drafts = $state<Record<string, string>>({});
  let typing = $state(false);
  let retrying = $state<string[]>([]);
  let feed = $state.raw<{ scrollToEntry?(id: string): void; followSend(): void }>();
  let composer = $state.raw<{ focusInput(): void; submit(): boolean }>();
  $effect(() => {
    if (focusTopicId && focusTopicId === view.topic && composer) {
      focusTopicId = null;
      void tick().then(() => composer?.focusInput());
    }
  });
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
    if (isAbortError(failure)) return;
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

  async function jumpTo(id: string, path: string | null = null, showMissing = !isMobileShell()) {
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
        if (showMissing) toast.error(translate("bots.quoteMissing"), { duration: 6000 });
        return;
      }
      if (view.mode !== "stream") {
        await openBotView(botId);
      }
      await tick();
      if (timeline.signal.aborted) return;
      feed?.scrollToEntry?.(id);
      highlighted = id;
      highlightedPath = path;
      clearTimeout(highlightTimer);
      highlightTimer = setTimeout(() => {
        highlighted = highlightedPath = null;
      }, 2000);
    } catch (failure) {
      if (timeline.signal.aborted || isAbortError(failure)) return;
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
        if (update.type !== "typing")
          void device.queryClient.invalidateQueries({ queryKey: ["bot-bookmarks", botId] });
        if (update.type === "topic_changed" || update.type === "reset") {
          void commands.invalidateTopicViews();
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
  const reloadOperations = $state<Record<string, Promise<void> | undefined>>({});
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
    await reloadOperations[scope]?.catch(() => undefined);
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
  const reloading = $derived(!!reloadOperations[scope]);
  function showReloadError(error: unknown) {
    if (isAbortError(error)) return;
    toast.error(error instanceof Error ? error.message : String(error), { duration: 6000 });
  }
  function reloadSession(topic: string | null) {
    return topic ? device.api.reloadBotTopic(botId, topic) : device.api.reloadBot(botId);
  }

  async function reload() {
    if (reloading) return;
    const draftScope = scope;
    const operation = reloadSession(view.topic);
    reloadOperations[draftScope] = operation;
    try {
      await operation;
      if (drafts[draftScope]?.trim() === "/reload") drafts[draftScope] = "";
      toast.success(translate("bots.reloadReady"));
    } catch (error) {
      showReloadError(error);
    } finally {
      delete reloadOperations[draftScope];
    }
  }

  async function retryNoReply() {
    const draftScope = scope;
    const topic = view.topic;
    const notice = detail.noReply;
    const message = topic
      ? detail.entries.find(
          (entry) => entry.id === notice?.message_id && entry.kind === "user_input",
        )
      : noReplyRetry.message;
    const retried = topic ? retriedNoticeId === notice?.id : noReplyRetry.retried;
    const noticeId = topic ? notice?.id : activeNoReplyId;
    if (
      topic &&
      (detail.topic?.id !== topic ||
        detail.topic.status !== "open" ||
        detail.topic.work_status.kind !== "idle")
    )
      return;
    if (reloading || retried || message?.kind !== "user_input" || !noticeId) return;
    const operation = (async () => {
      await reloadSession(topic);
      await deliver(message.content, null, topic ?? undefined);
      retriedNoticeId = noticeId;
    })();
    reloadOperations[draftScope] = operation;
    try {
      await operation;
    } catch (error) {
      showReloadError(error);
    } finally {
      delete reloadOperations[draftScope];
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

  // Undo re-bookmarks on the server. Preserve its previous sort time in this chat.
  let restoredBookmarks = $state<Record<string, { saved: string; original: string }>>({});
  function bookmarkOrderTime(item: BotMessage) {
    const prior = restoredBookmarks[item.id];
    return prior && prior.saved === item.bookmarked_at
      ? prior.original
      : (item.bookmarked_at ?? "");
  }

  async function changeBookmark(id: string, marked: boolean, undo = false, restoreTime?: string) {
    const key = ["bot-bookmarks", botId];
    const previous = undo
      ? device.queryClient.getQueryData<BotMessage[]>(key)?.find((item) => item.id === id)
      : undefined;
    const original = previous && bookmarkOrderTime(previous);
    try {
      const message = await device.api.setBotBookmark(botId, id, marked);
      timeline.message(message);
      if (view.topic && message.topics?.some((topic) => topic.id === view.topic))
        detail.received(view.topic, message);
      if (restoreTime && message.bookmarked_at)
        restoredBookmarks[id] = { saved: message.bookmarked_at, original: restoreTime };
      else delete restoredBookmarks[id];
      if (!marked) {
        device.queryClient.setQueryData<(typeof message)[]>(key, (items) =>
          items?.filter((item) => item.id !== id),
        );
        if (undo)
          toast.success(translate("bots.bookmarkRemoved"), {
            duration: 6000,
            action: {
              label: translate("common.undo"),
              onClick: () => void changeBookmark(id, true, false, original),
            },
          });
      }
      void device.queryClient.invalidateQueries({ queryKey: key });
      void device.queryClient.invalidateQueries({ queryKey: ["bot-message-context", botId] });
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error), { duration: 6000 });
    }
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
      if (isAbortError(failure)) return;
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
    updateTopic: commands.updateTopic,
    rename: commands.rename,
    get renaming() {
      return commands.renaming;
    },
    detail,
    composerPlaceholders(t: Translator) {
      return view.topic
        ? [t("botTopics.replyPlaceholder"), t("bots.commandHint")]
        : [t("bots.messagePlaceholder"), t("bots.topicHint"), t("bots.commandHint")];
    },
    createTopic,
    get topicsLoading() {
      return !openTopics.isError && (openTopics.isFetching || !!openTopics.hasNextPage);
    },
    get composerTopics() {
      return view.mode === "stream" ? topics : undefined;
    },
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
      return view.topic
        ? retriedNoticeId === detail.noReply?.id
        : noReplyRetry.retried || retriedNoticeId === activeNoReplyId;
    },
    get reloading() {
      return reloading;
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
    copyTopicLink: commands.copyTopicLink,
    jumpTo,
    addQuote,
    addWorkflowReference,
    setQuote,
    retry,
    quoteImage,
    quoteSpeaker,
    bookmarkOrderTime,
    changeBookmark,
    changeTodo,
    post,
    replyTodo,
    send,
    reload,
    retryNoReply,
  };
}
export type BotChatController = ReturnType<typeof createBotChat>;
