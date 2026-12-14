import { isAbortError } from "../../api/errors";
import { githubStar } from "$lib/githubStar.svelte";
import { onDestroy, onMount, untrack } from "svelte";
import { fromStore } from "svelte/store";
import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import { navigate } from "$lib/navigation";
import { claimChatEntryAutofocus } from "$lib/chatEntryAutofocus";
import { titleFromInitialPrompt } from "$lib/session-chat/sessionChat";
import { readStored, scopedKey, writeStored } from "$lib/storage";
import { defaultClientType } from "../../clients";
import { isTransientNetworkError } from "../../api/client";
import type { DeviceRuntime } from "../../device/runtime";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";

export function createNewChat(device: DeviceRuntime, scope: () => string | undefined) {
  const { createSession, loadSessionDetail } = device.sessions;
  const { loadSessionTimeline, resetTimelineState } = device.timeline;
  const { chatDraft, clearChatDraft } = device.chatDraft;
  const workspaceKey = scopedKey("pontia.chat.lastWorkspaceId", device.id);
  const clientKey = scopedKey("pontia.chat.lastCreationOptionId", device.id);
  const workspaceQuery = device.workspaceQueries.createWorkspacesQuery();
  const optionsQuery = device.sessionCreation.createSessionCreationOptionsQuery();
  const workspaces = $derived(workspaceQuery.data ?? []);
  const creationOptions = $derived(optionsQuery.data ?? []);
  let createWorkspaceId = $state("");
  const yoloKey = $derived(scopedKey("pontia.chatYolo", device.id, createWorkspaceId));
  let prefersYolo = $state(false);
  let creationOptionId = $state(readStored(clientKey) ?? defaultClientType);
  let reasoningEffort = $state("");
  let model = $state("");
  let creating = $state(false);
  let mounted = true;
  onDestroy(() => {
    mounted = false;
  });
  let actionError = $state<string | null>(null);
  let failedStart = $state<{ prompt: string; replaceEntry: boolean } | null>(null);
  let onboarding = $state(false);
  let deciding = $state(true);
  let autofocus = $state(false);
  let queryId = $state(new URLSearchParams(window.location.search).get("workspace"));
  onMount(() => {
    const sync = () => (queryId = new URLSearchParams(window.location.search).get("workspace"));
    window.addEventListener("popstate", sync);
    return () => window.removeEventListener("popstate", sync);
  });
  function selectWorkspace(id: string, remember = true) {
    if (id === createWorkspaceId) return;
    createWorkspaceId = id;
    prefersYolo = readStored(yoloKey) === "true";
    model = "";
    reasoningEffort = "";
    if (remember) writeStored(workspaceKey, id);
  }
  function selectClient(id: string, nextModel = "", effort = "") {
    creationOptionId = id;
    model = nextModel;
    reasoningEffort = effort;
  }
  $effect(() => {
    const list = workspaces,
      query = queryId;
    if (!list.length) return;
    untrack(() => {
      const id =
        [query, createWorkspaceId, readStored(workspaceKey)].find((id) =>
          list.some((w) => w.workspace_id === id),
        ) ?? list[0].workspace_id;
      selectWorkspace(id, id !== query);
    });
  });
  $effect(() => {
    if (deciding && !workspaceQuery.isPending && !workspaceQuery.isFetching) {
      onboarding = !workspaces.length && !workspaceQuery.error;
      autofocus = Boolean(workspaces.length && claimChatEntryAutofocus(device.id + ":/"));
      deciding = false;
    }
  });
  const selectedCreationOption = $derived(creationOptions.find((o) => o.id === creationOptionId));
  $effect(() => {
    if (selectedCreationOption) writeStored(clientKey, selectedCreationOption.id);
    else if (creationOptions.length) selectClient(creationOptions[0].id);
  });
  const supportsYolo = $derived(
    selectedCreationOption?.client_type !== "pi" && selectedCreationOption?.supports_yolo,
  );
  const yolo = $derived(Boolean(supportsYolo && prefersYolo));
  const canCreate = $derived(
    Boolean(createWorkspaceId && selectedCreationOption && !optionsQuery.isError && !creating),
  );
  const error = $derived(
    actionError ??
      (!isAbortError(optionsQuery.error) ? optionsQuery.error?.message : null) ??
      (workspaceQuery.error &&
      !isAbortError(workspaceQuery.error) &&
      !isTransientNetworkError(workspaceQuery.error.message)
        ? workspaceQuery.error.message
        : null),
  );
  const stream = fromStore(device.connection.sseStatus);
  let toasted: string | null = null;
  $effect(() => {
    if (
      !isMobileShell() &&
      !failedStart &&
      (actionError || stream.current === "open") &&
      error &&
      error !== toasted
    )
      toast.error(
        translate(
          actionError
            ? "chat.startFailed"
            : optionsQuery.isError
              ? "clients.loadFailed"
              : "workspaces.loadFailed",
        ),
        {
          description: error,
          duration: 6000,
          ...(!actionError
            ? {
                action: {
                  label: translate("common.retry"),
                  onClick: () => {
                    toasted = null;
                    if (optionsQuery.isError) void optionsQuery.refetch();
                    else {
                      deciding = true;
                      void workspaceQuery.refetch();
                    }
                  },
                },
              }
            : {}),
        },
      );
    toasted = error;
  });
  async function startChat(initialPrompt: string, replaceEntry = false): Promise<boolean> {
    if (!canCreate || !selectedCreationOption || !initialPrompt.trim()) return false;
    const workspaceId = createWorkspaceId;
    creating = true;
    actionError = null;
    try {
      const result = await createSession({
        client_type: selectedCreationOption.client_type,
        ...(yolo ? { mode: "yolo" as const } : {}),
        ...(selectedCreationOption.model_catalog_key && model ? { model } : {}),
        ...(reasoningEffort ? { reasoning_effort: reasoningEffort } : {}),
        workspace_id: workspaceId,
        title: titleFromInitialPrompt(initialPrompt),
        include_standalone_session_instructions: true,
        initial_task: { input: initialPrompt, metadata: { source: "dashboard_chat" } },
        metadata: {
          ...selectedCreationOption.metadata,
          source: "dashboard_chat",
          title_source: "input",
        },
      });
      void githubStar.recordSend();
      if (!mounted) return true;
      writeStored(workspaceKey, workspaceId);
      clearChatDraft();
      failedStart = null;
      resetTimelineState(result.session.session_id);
      if (scope() === undefined && !replaceEntry)
        void navigate(`/chat/${result.session.session_id}`);
      else
        void navigate(`/chat/${result.session.session_id}`, undefined, {
          scope: scope(),
          ...(replaceEntry ? { replaceState: true } : {}),
        });
      void Promise.all([
        loadSessionDetail(result.session.session_id),
        loadSessionTimeline(result.session.session_id, {
          mode: "rebuild",
          ...(result.session.capabilities.topology === true ? { topology: true } : {}),
        }),
      ]).catch((error) => {
        if (isAbortError(error)) return;
        actionError = error instanceof Error ? error.message : String(error);
      });
      return true;
    } catch (error) {
      if (isAbortError(error)) return false;
      actionError = error instanceof Error ? error.message : String(error);
      failedStart = { prompt: initialPrompt, replaceEntry };
      return false;
    } finally {
      creating = false;
    }
  }

  return {
    chatDraft,
    startChat,
    selectClient,
    get yolo() {
      return yolo;
    },
    set yolo(value: boolean) {
      if (!supportsYolo || !createWorkspaceId) return;
      prefersYolo = value;
      writeStored(yoloKey, value ? "true" : null);
    },
    get workspaceId() {
      return createWorkspaceId;
    },
    set workspaceId(id: string) {
      selectWorkspace(id);
    },
    get creationOptionId() {
      return creationOptionId;
    },
    set creationOptionId(id: string) {
      selectClient(id);
    },
    get model() {
      return model;
    },
    set model(value: string) {
      model = value;
    },
    get reasoningEffort() {
      return reasoningEffort;
    },
    set reasoningEffort(value: string) {
      reasoningEffort = value;
    },
    get creating() {
      return creating;
    },
    get canCreate() {
      return canCreate;
    },
    get error() {
      return error;
    },
    get startFailure() {
      return failedStart ? actionError : null;
    },
    async retryError() {
      if (failedStart) {
        await startChat(failedStart.prompt, failedStart.replaceEntry);
        return;
      }
      deciding = true;
      if (optionsQuery.isError) void optionsQuery.refetch();
      else void workspaceQuery.refetch();
    },
    get autofocus() {
      return autofocus;
    },
    get workspaces() {
      return workspaces;
    },
    get workspacesLoading() {
      return workspaceQuery.isFetching;
    },
    get selectedWorkspace() {
      return workspaces.find((w) => w.workspace_id === createWorkspaceId) ?? null;
    },
    get creationOptions() {
      return creationOptions;
    },
    get selectedCreationOption() {
      return selectedCreationOption;
    },
    get loading() {
      return !workspaces.length && (workspaceQuery.isPending || deciding);
    },
    get onboarding() {
      return onboarding;
    },
    completeOnboarding() {
      onboarding = false;
    },
  };
}
export type NewChatController = ReturnType<typeof createNewChat>;
