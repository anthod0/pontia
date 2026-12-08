import { onDestroy } from "svelte";
import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import { uploadMessage } from "$lib/uploads/message";
import type { UploadDraftState } from "$lib/uploads/draft";
import { findChatCommand, type ChatCommand } from "$lib/chatCommands";
import type { MessageMode } from "../../api/types";
import { useDeviceRuntime } from "../../device/context";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import { createQuery } from "@tanstack/svelte-query";
import { workflowReferenceMessage } from "../workflows/reference";
import { createWorkflowReferenceDraft } from "../workflows/referenceDraft.svelte";
import { createInputHistory } from "./inputHistory";

function workflowTarget(draftId: string | undefined) {
  if (!draftId) return null;
  const separator = draftId.indexOf(":");
  if (separator < 0) return null;
  const kind = draftId.slice(0, separator);
  if (kind !== "bot" && kind !== "session") return null;
  return {
    kind,
    id:
      kind === "bot"
        ? draftId.slice(separator + 1).split(":topic:")[0]
        : draftId.slice(separator + 1),
  } as const;
}

export function createComposer(options: {
  value: string;
  draftId?: string;
  retainDraft?: boolean;
  disabled?: boolean;
  busy?: boolean;
  submitDisabled?: boolean;
  commands: ChatCommand[];
  topicsLoading?: boolean;
  onCreateTopic?: (title: string) => Promise<string>;
  onSelectTopic?: (id: string) => void;
  onSubmit: (message: string, mode: MessageMode) => void | Promise<boolean | void>;
  closeExpanded: () => void;
}) {
  const device = useDeviceRuntime();
  const history = $derived(createInputHistory(device.id, options.draftId ?? "new"));
  const { createUploadDraft } = device.uploadDrafts;
  const referenceDraft = $derived(
    options.draftId ? createWorkflowReferenceDraft(device.id, options.draftId) : null,
  );
  const workflowReferences = $derived(referenceDraft?.references ?? []);
  const target = $derived(workflowTarget(options.draftId));
  const workflows = createQuery(
    () => {
      const currentTarget = target;
      return {
        queryKey: [
          "workflows",
          device.id,
          currentTarget?.kind ?? "composer",
          currentTarget?.id ?? "none",
        ] as const,
        queryFn: ({ signal }: { signal: AbortSignal }) =>
          currentTarget
            ? device.api.listWorkflows(
                currentTarget.kind === "bot"
                  ? { botId: currentTarget.id }
                  : { sessionId: currentTarget.id },
                signal,
              )
            : Promise.resolve([]),
        enabled: currentTarget !== null && workflowReferences.length > 0,
      };
    },
    () => device.queryClient,
  );
  const workflowDetails = $derived(workflows.data ?? []);
  const currentWorkflowReferences = $derived(
    workflowReferences.map((reference) => {
      const current = workflowDetails.find(
        (workflow) => workflow.workflow_id === reference.workflow_id,
      );
      return current ? { workflow_id: current.workflow_id, title: current.title } : reference;
    }),
  );
  let attachments = $state<UploadDraftState>({ ready: false, items: [], warning: null });
  let uploads = $state<ReturnType<typeof createUploadDraft> | null>(null);
  $effect(() => {
    if (!options.draftId) return;
    const retained = options.retainDraft;
    const draft = retained
      ? device.uploadDrafts.getRetainedUploadDraft(options.draftId)
      : createUploadDraft(options.draftId);
    uploads = draft;
    const unsubscribe = draft.subscribe((state) => {
      attachments = state;
    });
    return () => {
      unsubscribe();
      if (!retained) draft.destroy();
    };
  });
  let sentAwaitingCleanup = $state(false);
  let sending = $state(false);
  let submissionError = $state<string | null>(null);
  let failedValue = "";
  let failedMode: MessageMode = "immediate";
  const submissionToastId = "composer-submit-error";
  let mounted = true;
  onDestroy(() => {
    mounted = false;
    toast.dismiss(submissionToastId);
  });
  let creatingTitle = $state<string | null>(null);
  let topicFailure = $state<{ draft: string; reason: string } | null>(null);
  $effect(() => {
    if (topicFailure && topicFailure.draft !== options.value) topicFailure = null;
  });
  const topicCreation = {
    get loading() {
      return options.topicsLoading;
    },
    get pending() {
      return creatingTitle;
    },
    get error() {
      return topicFailure?.reason;
    },
    async create(title: string) {
      if (!options.onCreateTopic || creatingTitle !== null) return;
      const draft = options.value;
      creatingTitle = title;
      topicFailure = null;
      let id: string;
      try {
        id = await options.onCreateTopic(title);
      } catch (error) {
        topicFailure = { draft, reason: error instanceof Error ? error.message : String(error) };
        return;
      } finally {
        creatingTitle = null;
      }
      if (mounted && options.value === draft) {
        options.value = "";
        options.onSelectTopic?.(id);
      }
    },
  };
  const uploadBlocked = $derived(
    Boolean(options.draftId) &&
      (!attachments.ready || attachments.items.some((item) => item.status !== "complete")),
  );
  const uploadInProgress = $derived(
    Boolean(options.draftId) &&
      (!attachments.ready ||
        attachments.items.some((item) => item.status === "hashing" || item.status === "uploading")),
  );
  const uploadFailed = $derived(
    attachments.items.some((item) => item.status === "failed" || item.status === "select"),
  );
  const completedFiles = $derived(
    attachments.items.flatMap((item) =>
      !item.secret && item.status === "complete" && item.upload?.path
        ? [{ name: item.name, path: item.upload.path }]
        : [],
    ),
  );
  const completedSecrets = $derived(
    attachments.items.flatMap((item) =>
      item.secret && item.status === "complete" && item.upload?.path
        ? [{ ...item.secret, path: item.upload.path }]
        : [],
    ),
  );
  const uploadUnavailable = $derived(
    options.disabled || options.busy || sending || !attachments.ready,
  );
  const command = $derived(findChatCommand(options.value, options.commands));
  $effect(() => {
    if (submissionError && options.value !== failedValue) submissionError = null;
  });
  const commandArgument = $derived(
    command ? options.value.trim().slice(command.name.length).trim() : "",
  );
  const cannotSubmit = $derived(
    options.disabled ||
      options.busy ||
      sending ||
      (command
        ? Boolean(command.disabledReason) || (command.name === "/rename" && !commandArgument)
        : options.submitDisabled ||
          uploadBlocked ||
          (!options.value.trim() &&
            currentWorkflowReferences.length === 0 &&
            completedFiles.length === 0 &&
            completedSecrets.length === 0)),
  );

  /** Returns false when the composer cannot submit right now. */
  function submit(mode: MessageMode = "immediate"): boolean {
    if (cannotSubmit) return false;
    if (command) executeCommand(command);
    else void submitMessage(mode);
    return true;
  }

  async function submitMessage(mode: MessageMode): Promise<void> {
    const draft = uploads;
    const sentWorkflowReferences = currentWorkflowReferences;
    sending = true;
    submissionError = null;
    toast.dismiss(submissionToastId);
    try {
      if (!sentAwaitingCleanup) {
        const input = options.value;
        const sentHistory = history;
        const submitted = await options.onSubmit(
          uploadMessage(
            workflowReferenceMessage(sentWorkflowReferences, input),
            completedFiles,
            completedSecrets,
          ),
          mode,
        );
        if (submitted !== false) {
          sentHistory.sent(input, options.value);
          referenceDraft?.clearSent(sentWorkflowReferences);
        }
        sentAwaitingCleanup = submitted === true;
      }
      if (sentAwaitingCleanup) {
        await draft?.clear();
        sentAwaitingCleanup = false;
      }
    } catch (error) {
      // Sent messages keep their attachments until cleanup succeeds, so the error stays until the user retries.
      const message = error instanceof Error ? error.message : String(error);
      if (isMobileShell()) {
        submissionError = message;
        failedValue = options.value;
        failedMode = mode;
      } else
        toast.error(message, {
          id: submissionToastId,
          duration: Number.POSITIVE_INFINITY,
          closeButton: true,
          important: true,
          action: {
            label: translate("common.retry"),
            onClick: (event) => {
              if (!submit(mode)) event.preventDefault();
            },
          },
        });
    } finally {
      sending = false;
    }
  }

  function executeCommand(command: ChatCommand): void {
    if (options.disabled || options.busy || command.disabledReason) return;
    if (command.name === "/rename") {
      if (!commandArgument) return;
      options.closeExpanded();
      command.run(commandArgument);
      return;
    }
    options.value = command.name;
    options.closeExpanded();
    command.run();
  }

  return {
    get topicCreation() {
      return options.onCreateTopic ? topicCreation : undefined;
    },
    get history() {
      return history;
    },
    get attachments() {
      return attachments;
    },
    get uploads() {
      return uploads;
    },
    get sentAwaitingCleanup() {
      return sentAwaitingCleanup;
    },
    get sending() {
      return sending;
    },
    get uploadUnavailable() {
      return uploadUnavailable;
    },
    get uploadInProgress() {
      return uploadInProgress;
    },
    get uploadFailed() {
      return uploadFailed;
    },
    get cannotSubmit() {
      return cannotSubmit;
    },
    get command() {
      return command;
    },
    get workflowReferences() {
      return currentWorkflowReferences;
    },
    get workflowDetails() {
      return workflowDetails;
    },
    get workflowReferencePulse() {
      return referenceDraft?.pulse ?? null;
    },
    get submissionError() {
      return submissionError;
    },
    dismissSubmissionError() {
      submissionError = null;
    },
    retrySubmission() {
      return submit(failedMode);
    },
    removeWorkflowReference(workflowId: string) {
      if (!sending && !options.busy) referenceDraft?.remove(workflowId);
    },
    removeLastWorkflowReference() {
      return sending || options.busy ? false : (referenceDraft?.removeLast() ?? false);
    },
    submit,
    executeCommand,
  };
}
export type ComposerController = ReturnType<typeof createComposer>;

export type ComposerTopicCreation = NonNullable<ReturnType<typeof createComposer>["topicCreation"]>;
