import { translate } from "$lib/i18n";
import { onMount, untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { fromStore } from "svelte/store";
import { toast } from "svelte-sonner";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import { useDeviceRuntime } from "../../device/context";
import { ApiError, isAbortError } from "../../api/errors";
import type { Interaction, InteractionResponse } from "../../api/types";
export function createInteractions(sessionId: () => string) {
  const device = useDeviceRuntime();
  const { getInteraction, listPendingInteractions, respondInteraction } = device.api;
  const { subscribeDashboardEvents } = device.events;
  const { openEpoch } = device.connection;

  let interactions = $state.raw<Interaction[]>([]);
  let submitting = $state.raw<Interaction | null>(null);
  const dismissed = new SvelteSet<string>();
  let error = $state<string | null>(null);
  let lastToastedError: string | null = null;
  let mounted = $state(false);
  let generation = 0;
  let activeSession = "";
  let reading: AbortController | undefined;
  let refreshQueued = false;

  async function refresh() {
    refreshQueued = true;
    if (reading) return;
    const controller = (reading = new AbortController());
    try {
      while (refreshQueued && mounted && !controller.signal.aborted) {
        refreshQueued = false;
        const current = generation;
        const session = sessionId();
        if (!session) continue;
        try {
          const snapshot = await listPendingInteractions(session, controller.signal);
          if (controller.signal.aborted) return;
          if (current === generation) {
            interactions =
              submitting &&
              !snapshot.some((item) => item.interaction_id === submitting?.interaction_id)
                ? [...snapshot, submitting]
                : snapshot;
            error = null;
          }
        } catch (cause) {
          if (
            !controller.signal.aborted &&
            current === generation &&
            connection.current !== null &&
            !isAbortError(cause)
          )
            error = cause instanceof Error ? cause.message : String(cause);
        }
      }
    } finally {
      if (controller === reading) reading = undefined;
    }
  }

  function notifyFailure(description: string) {
    toast.error(translate("interaction.failed"), { description, duration: 6000 });
  }

  async function respond(interaction: Interaction, response: InteractionResponse) {
    const id = interaction.interaction_id;
    if (submitting || dismissed.has(id)) return;
    const current = generation;
    const session = sessionId();
    submitting = interaction;
    error = null;
    try {
      await respondInteraction(session, id, response);
      if (current === generation) dismissed.add(id);
    } catch (cause) {
      if (current !== generation) return;
      let failure = cause;
      if (cause instanceof ApiError && cause.status === 409) {
        try {
          const result = await getInteraction(session, id);
          if (current !== generation) return;
          if (result.state !== "pending") {
            dismissed.add(id);
            if (result.state === "expired") notifyFailure(translate("interaction.unavailable"));
            return;
          }
        } catch (readError) {
          if (current !== generation) return;
          failure = readError;
        }
      }
      if (!isAbortError(failure))
        notifyFailure(failure instanceof Error ? failure.message : String(failure));
    } finally {
      if (current === generation) submitting = null;
    }
  }

  $effect(() => {
    if (!isMobileShell() && error && error !== lastToastedError) {
      notifyFailure(error);
      lastToastedError = error;
    }
    if (!error) lastToastedError = null;
  });

  $effect(() => {
    const session = sessionId();
    if (!mounted || session === activeSession) return;
    untrack(() => {
      activeSession = session;
      generation += 1;
      interactions = [];
      dismissed.clear();
      submitting = null;
      error = null;
      void refresh();
    });
  });
  const connection = fromStore(openEpoch);
  onMount(() => {
    mounted = true;
    const stop = openEpoch.subscribe((epoch) => {
      reading?.abort();
      reading = undefined;
      if (epoch !== null && activeSession) void refresh();
    });
    const unsubscribe = subscribeDashboardEvents((event) => {
      if (
        event.kind === "interactions_resync" ||
        (event.kind === "interaction_changed" && event.session_id === sessionId())
      )
        void refresh();
    });
    return () => {
      stop();
      mounted = false;
      reading?.abort();
      generation += 1;
      unsubscribe();
    };
  });

  return {
    get interactions() {
      return interactions.filter((item) => !dismissed.has(item.interaction_id));
    },
    get submitting() {
      return submitting?.interaction_id;
    },
    get error() {
      return error;
    },
    respond,
  };
}
