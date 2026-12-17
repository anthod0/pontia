import { createBookmarkActions } from "./botBookmarks";
import { ApiError, isAbortError } from "../../api/errors";
import { createTopicCommands } from "./topicCommands.svelte";
import { page } from "$app/state";
import { botTopicView, openBotView } from "./topicRoute";
import { createInfiniteQuery, createQuery } from "@tanstack/svelte-query";
import { createBotTopicDetail, topicListOptions } from "./botTopicDetail.svelte";
import { setBotTodo } from "./botTodos.svelte";
import { onDestroy, onMount, tick, untrack } from "svelte";
import { toast } from "svelte-sonner";
import { BotTimeline, compareBotEntries } from "$lib/botTimeline.svelte";
import { useDeviceRuntime } from "../../device/context";
import { openBotChatStream } from "../../services/botChatStream";
import { quotedMessage, type BotQuote } from "$lib/botQuote";
import { isImagePath } from "$lib/downloads/localFilePath";
import { createQuoteDraft } from "$lib/botQuoteDraft";
import { translate, type Translator } from "$lib/i18n";
import { showErrorToast } from "$lib/errorToast";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import type {
  BotEntry,
  BotMessage,
  BotNotice,
  FailureInfo,
  WorkflowListItemView,
} from "../../api/types";
import { createWorkflowReferenceDraft } from "../workflows/referenceDraft.svelte";
import { SvelteMap } from "svelte/reactivity";
import { BotOutbox, sendFailure } from "./botOutbox.svelte";

const NO_REPLY_GRACE_MS = 1500;

export function createBotChat(botId: string) {
  const device = useDeviceRuntime();
  const view = $derived(botTopicView(page.url.searchParams));
  const detail = createBotTopicDetail(device, botId, () => view.topic);
  const bots = createQuery(
    () => ({ queryKey: ["bots"], queryFn: ({ signal }) => device.api.listBots(signal) }),
    () => device.queryClient,
  );
  const loadTopics = $derived(view.mode !== "list" || isMobileShell());
  const openTopics = createInfiniteQuery(
    () => ({ ...topicListOptions(device, botId, "open"), enabled: loadTopics }),
    () => device.queryClient,
  );
  const topics = $derived(openTopics.data?.pages.flatMap((page) => page.topics) ?? []);
  const topicOwner = $derived(bots.data?.find((bot) => bot.bot_id === botId));
  const mentions = $derived([
    ...(bots.data ?? []).map((bot) => ({ kind: "bot" as const, name: bot.name, bot })),
    ...topics.map(({ title }) => ({ kind: "topic" as const, name: title, bot: topicOwner })),
  ]);
  const pinnedTopics = $derived(topics.filter((topic) => topic.pinned));
  $effect(() => {
    if (
      loadTopics &&
      openTopics.isSuccess &&
      openTopics.hasNextPage &&
      !openTopics.isFetching &&
      (view.mode !== "list" || pinnedTopics.length === topics.length)
    )
      void openTopics.fetchNextPage();
  });
  let focusTopicId = $state<string | null>(null);
  async function createTopic(title: string) {
    const { topic } = await device.api.createBotTopic(botId, { title });
    detail.seed(topic);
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
  let draftHint = $state<{ scope: string; text: string; hint: string }>();
  let drafts = $state<Record<string, string>>({});
  let typing = $state(false);
  const retries = new SvelteMap<string, { count: number; failure?: FailureInfo }>();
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
  let queuedMessages = $state<Record<string, string>>({});
  let highlightTimer: ReturnType<typeof setTimeout> | undefined;
  const actionToastId = "bot-action-error";
  onDestroy(() => {
    clearTimeout(highlightTimer);
    toast.dismiss(actionToastId);
  });

  function showActionError(failure: unknown, retry: (event: MouseEvent) => void, origin = scope) {
    if (isAbortError(failure)) return;
    showErrorToast(failure, {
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
          const matched = outbox.observe(update.message, update.message.topics?.[0]?.id ?? null);
          timeline.message(update.message, matched);
          for (const topic of update.message.topics ?? [])
            detail.received(topic.id, update.message);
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
    queuedDelivery(message, topicId);
  }
  function queuedDelivery(message: BotMessage & { delivery?: string }, topicId?: string) {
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
    return message;
  }
  // The composer and a todo's reply box both send through here, so a reply matches quoting first and sending from the composer.
  async function post(content: string, sentQuote: BotQuote | null) {
    toast.dismiss(actionToastId);
    const topic = detail.topic?.status === "archived" ? null : view.topic;
    await reloadOperations[scope]?.catch(() => undefined);
    return deliver(content, sentQuote, topic ?? undefined);
  }

  const outbox = new BotOutbox(
    (topic) =>
      topic ? (topic === view.topic ? detail.entries.at(-1) : undefined) : timeline.entries.at(-1),
    async ({ topic, row }) => {
      await reloadOperations[topic ? `${botId}:topic:${topic}` : botId]?.catch(() => undefined);
      return topic
        ? device.api.sendBotMessage(botId, row.content, topic)
        : device.api.sendBotMessage(botId, row.content);
    },
    (message, topic, alreadyVisible, failures) => {
      if (failures && message.status === "failed") retries.set(message.id, { count: failures + 1 });
      if (!alreadyVisible || message.status === "failed") {
        timeline.message(message, true);
        if (topic) detail.received(topic, message);
      }
      if (topic) void device.queryClient.invalidateQueries({ queryKey: ["bot-topics", botId] });
      queuedDelivery(message, topic ?? undefined);
    },
  );
  $effect.pre(() => {
    const main = timeline.entries;
    const topic = view.topic;
    const replies = detail.entries;
    untrack(() => {
      if (!outbox.items.length) return;
      for (const row of main)
        if (row.kind === "user_input" && !row.topics?.length) outbox.observe(row, null);
      if (topic)
        for (const row of replies) if (row.membership === "reply") outbox.observe(row, topic);
    });
  });
  const conversation = $derived(
    view.topic
      ? detail.entries.filter((entry) => entry.membership === "reply" || "session_id" in entry)
      : timeline.entries.filter(
          (entry) => entry.kind !== "workflow" && entry.kind !== "peer_message",
        ),
  );
  const last = $derived(conversation.at(-1));
  const latestSuccessfulReply = $derived(
    (view.topic && detail.laterSuccessfulReply) ||
      conversation.findLast(
        (row) => row.kind === "bot_reply" && row.status === "normal" && !row.failure,
      ),
  );
  const idle = $derived(
    view.topic
      ? detail.topic?.id === view.topic &&
          detail.topic.status === "open" &&
          detail.topic.work_status.kind === "idle" &&
          !detail.query.error
      : timeline.hasLiveStatus &&
          timeline.status.kind === "idle" &&
          !timeline.historyError &&
          !timeline.refreshError,
  );
  const unanswered = $derived(
    idle &&
      last?.kind === "user_input" &&
      !last.failure &&
      last.status === "normal" &&
      last.no_reply &&
      (!view.topic || !detail.focused || detail.topic?.latest_reply?.id === last.id)
      ? last
      : null,
  );

  let unansweredId = $state<string>();
  $effect.pre(() => {
    const message = unanswered;
    const remaining = message ? Date.parse(message.created_at) + NO_REPLY_GRACE_MS - Date.now() : 0;
    if (message && remaining > 0) {
      unansweredId = undefined;
      const timer = setTimeout(() => (unansweredId = message.id), remaining);
      return () => clearTimeout(timer);
    }
    unansweredId = message?.id;
  });

  function canRetryNotice(entry: BotNotice) {
    return idle && !timeline.signal.aborted && !detail.focused && last?.id === entry.id;
  }

  // Session-level failures have no turn ID. Resend only an unambiguous outstanding input.
  const pendingInput = $derived.by(() => {
    let input: BotMessage | null = null;
    for (const row of conversation.toReversed()) {
      if (!input && "session_id" in row) continue;
      if (row.kind !== "user_input") return input;
      if (input) return null;
      input = row;
    }
    return (view.topic ? detail.query.hasNextPage : timeline.before) ? null : input;
  });

  async function retryNotice(entry: BotNotice) {
    if (reloading || !canRetryNotice(entry)) return;
    let message = pendingInput;
    if (entry.session_id && entry.turn_id) {
      const turn = await device.api.getTurn(entry.session_id, entry.turn_id, {
        signal: timeline.signal,
      });
      const id = /^<source type="(?:user|cowork)" message_id="([^"\s]+)" (?:\/>|request_id=")/.exec(
        turn.input?.summary ?? "",
      )?.[1];
      if (!id) throw new Error(translate("failure.enterPrompt"));
      const local = conversation.find((row) => row.id === id);
      message =
        local?.kind === "user_input"
          ? local
          : ((await device.api.getBotMessageContext(botId, id, timeline.signal)).messages.find(
              (row) => row.id === id && row.kind === "user_input",
            ) ?? null);
    }
    if (!message) throw new Error(translate("failure.enterPrompt"));
    if (reloading || !canRetryNotice(entry)) return;
    if (message.status === "failed") await retry(message.id, view.topic ?? undefined);
    else await reloadAndResend(message);
  }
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

  async function reloadAndResend(message: BotMessage) {
    const draftScope = scope;
    const topic = view.topic;
    if (reloading) return;
    const operation = (async () => {
      await reloadSession(topic);
      await deliver(message.content, null, topic ?? undefined);
    })();
    reloadOperations[draftScope] = operation;
    try {
      await operation;
    } finally {
      delete reloadOperations[draftScope];
    }
  }

  function send(content: string) {
    const sentQuote = quote;
    feed?.followSend();
    outbox.send(
      { content, quote: sentQuote, topic: view.topic },
      sentQuote ? quotedMessage(sentQuote, content) : content,
    );
    drafts[scope] = "";
    setQuote(null);
    return Promise.resolve(true);
  }

  async function replyTodo(todo: BotQuote, text: string, retry: () => boolean): Promise<boolean> {
    const origin = scope;
    try {
      const message = await post(text, todo);
      return message.status !== "failed";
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

  const bookmarks = createBookmarkActions(device, (message) => {
    timeline.message(message);
    if (view.topic && message.topics?.some((topic) => topic.id === view.topic))
      detail.received(view.topic, message);
  });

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
    const local = outbox.items.find((item) => item.row.id === id);
    if (local) return outbox.retry(local);
    if (retrying.includes(id)) return;
    if (!topicId && detail.entries.some((entry) => entry.id === id && entry.membership === "reply"))
      topicId = view.topic ?? undefined;
    retrying = [...retrying, id];
    toast.dismiss(actionToastId);
    try {
      const message = await device.api.retryBotMessage(botId, id);
      if (message.status === "failed")
        retries.set(id, { count: (retries.get(id)?.count ?? 1) + 1 });
      else retries.delete(id);
      showDelivery(message, topicId);
      if (topicId) await device.queryClient.invalidateQueries({ queryKey: ["bot-topics", botId] });
    } catch (failure) {
      if (isAbortError(failure)) return;
      retries.set(id, { count: (retries.get(id)?.count ?? 1) + 1, failure: sendFailure(failure) });
      timeline.refresh();
    } finally {
      retrying = retrying.filter((messageId) => messageId !== id);
    }
  }
  return {
    botId,
    rowKey: outbox.key,
    posting: (id: string) => outbox.posting(id, view.topic),
    get mainEntries() {
      return outbox.withLocalRows(timeline.entries, null);
    },
    get topicEntries() {
      return outbox.withLocalRows(detail.entries, view.topic);
    },
    failedLocal(id: string) {
      return outbox.items.find((item) => item.row.id === id && item.row.status === "failed")?.row;
    },
    editLocal(id: string) {
      const item = outbox.items.find((item) => item.row.id === id);
      if (!item) return;
      drafts[scope] = [item.content, drafts[scope]].filter(Boolean).join("\n\n");
      setQuote(item.quote);
      outbox.remove(id);
      composer?.focusInput();
    },
    deleteLocal: (id: string) => outbox.remove(id),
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
    get pinnedTopics() {
      return pinnedTopics;
    },
    get bots() {
      return bots.data;
    },
    get mentions() {
      return mentions;
    },
    get composerTopics() {
      return view.mode === "stream" ? topics : undefined;
    },
    get view() {
      return view;
    },
    async automationDraft(text: string, hint: string) {
      drafts[scope] = [drafts[scope], text].filter(Boolean).join("\n");
      draftHint = { scope, text, hint };
      await tick();
      composer?.focusInput();
    },
    get automationHint() {
      return draftHint?.scope === scope && drafts[scope]?.includes(draftHint.text)
        ? draftHint.hint
        : "";
    },
    get draftId() {
      return draftId;
    },
    get draft() {
      return drafts[scope] ?? "";
    },
    get openTodoCount() {
      return view.topic ? (detail.topic?.open_todo_count ?? 0) : timeline.openTodoCount;
    },
    get workStatus() {
      return view.topic
        ? (detail.topic?.work_status ?? { kind: "idle" as const })
        : timeline.status;
    },
    get typing() {
      return !view.topic && typing;
    },
    sendStatus(id: string) {
      const local = outbox.items.find((item) => item.row.id === id);
      const attempt = retries.get(id);
      return {
        retrying: local
          ? local.failures > 0 && local.row.status !== "failed"
          : retrying.includes(id),
        count: local?.failures ?? attempt?.count ?? 1,
        failure: attempt?.failure,
      };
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
    get unansweredId() {
      return unansweredId;
    },
    get reloading() {
      return reloading;
    },
    get queued() {
      return !!queuedMessages[view.topic ?? botId];
    },
    set draft(value: string) {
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
    bookmarkOrderTime: (item: BotMessage) => bookmarks.orderTime(botId, item),
    changeBookmark: (id: string, marked: boolean, undo = false) =>
      bookmarks.change(botId, id, marked, undo),
    changeTodo,
    post,
    replyTodo,
    send,
    reload,
    isEntryVisible(entry: BotEntry) {
      return (
        !("session_id" in entry) ||
        !latestSuccessfulReply ||
        compareBotEntries(latestSuccessfulReply, entry) <= 0
      );
    },
    canRetryNotice(entry: BotNotice) {
      return canRetryNotice(entry) && (!!(entry.turn_id && entry.session_id) || !!pendingInput);
    },
    retryNotice,
    async retryNoReply() {
      if (unanswered) await reloadAndResend(unanswered).catch(showReloadError);
    },
  };
}
export type BotChatController = ReturnType<typeof createBotChat>;
