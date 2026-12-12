import { onDestroy } from "svelte";
import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import { uploadMessage } from "$lib/uploads/message";
import type { UploadDraftState } from "$lib/uploads/draft";
import { findChatCommand, type ChatCommand } from "$lib/chatCommands";
import type { DeviceSecret, MessageMode, WorkflowListItemView } from "../../api/types";
import { useDeviceRuntime } from "../../device/context";
import { showErrorToast } from "$lib/errorToast";
import { createQuery } from "@tanstack/svelte-query";
import { workflowListQuery } from "../workflows/queries";
import { workflowReferenceMessage } from "../workflows/reference";
import { createWorkflowReferenceDraft } from "../workflows/referenceDraft.svelte";
import { createInputHistory } from "./inputHistory";
import { nextDetectedSecret } from "./detectedSecret";

function workflowTarget(draftId: string | undefined) {
  if (!draftId) return null;
  const separator = draftId.indexOf(":");
  if (separator < 0) return null;
  const kind = draftId.slice(0, separator);
  const value = draftId.slice(separator + 1);
  if (kind === "session") return { kind, id: value } as const;
  if (kind !== "bot") return null;
  const [id, topicId] = value.split(":topic:");
  return { kind, id, topicId } as const;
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
  const workflows = createQuery<WorkflowListItemView[]>(
    () => {
      const currentTarget = target;
      return {
        ...(currentTarget
          ? workflowListQuery(device, currentTarget)
          : {
              queryKey: ["workflows", device.id, "composer", "none"],
              queryFn: () => Promise.resolve([]),
            }),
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
  let failedDraft = $state<string | null>(null);
  const submissionToastId = "composer-submit-error";
  $effect(() => {
    if (failedDraft !== null && options.value !== failedDraft) {
      failedDraft = null;
      toast.dismiss(submissionToastId);
    }
  });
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
      item.status === "complete" && item.upload?.path
        ? [{ name: item.name, path: item.upload.path }]
        : [],
    ),
  );
  const completedSecrets = $derived(
    attachments.items.flatMap((item) => (item.secret ? [item.secret] : [])),
  );
  const uploadUnavailable = $derived(
    options.disabled || options.busy || sending || !attachments.ready,
  );
  const command = $derived(findChatCommand(options.value, options.commands));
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

  let detected = $state<ReturnType<typeof nextDetectedSecret>>(null);
  let reviewedText: string | undefined;
  let reviewedEnd = 0;
  let reviewedDraft: typeof uploads;
  function reviewSecrets() {
    if (detected) return true;
    if (!uploads || sentAwaitingCleanup) return false;
    if (options.value !== reviewedText || uploads !== reviewedDraft) reviewedEnd = 0;
    reviewedText = options.value;
    reviewedDraft = uploads;
    detected = nextDetectedSecret(options.value, reviewedEnd);
    return !!detected;
  }

  async function reviewPaste() {
    if (uploads && !attachments.ready) {
      const draft = uploads;
      const text = options.value;
      await draft.initialized;
      if (!mounted || uploads !== draft || options.value !== text || !attachments.ready) return;
    }
    reviewSecrets();
  }

  function finishReview(secret?: DeviceSecret) {
    if (mounted && detected && uploads === reviewedDraft && options.value === reviewedText) {
      if (secret) {
        uploads?.addSecret(secret);
        options.value =
          options.value.slice(0, detected.start) +
          secret.masked_preview +
          options.value.slice(detected.end);
        reviewedText = options.value;
        reviewedEnd = detected.start + secret.masked_preview.length;
      } else {
        reviewedEnd = detected.end;
      }
    }
    detected = null;
  }

  /** Returns false when the composer cannot submit right now. */
  function submit(mode: MessageMode = "immediate"): boolean {
    if (cannotSubmit) return false;
    if (command) executeCommand(command);
    else {
      if (reviewSecrets()) return false;
      void submitMessage(mode);
    }
    return true;
  }

  async function submitMessage(mode: MessageMode): Promise<void> {
    const draft = uploads;
    const sentWorkflowReferences = currentWorkflowReferences;
    sending = true;
    failedDraft = null;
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
          reviewedText = undefined;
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
      if (!mounted) return;
      failedDraft = options.value;
      showErrorToast(error, {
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
    get detected() {
      return detected;
    },
    reviewPaste,
    finishReview,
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
