import { translate } from "$lib/i18n";
import { onMount, untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { fromStore } from "svelte/store";
import { toast } from "svelte-sonner";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import { useDeviceRuntime } from "../../device/context";
import { ApiError } from "../../api/errors";
import type { Interaction } from "../../api/types";
export function createInteractions(sessionId: () => string) {
  const device = useDeviceRuntime();
  const { getInteraction, listPendingInteractions, respondInteraction } = device.api;
  const { subscribeDashboardEvents } = device.events;
  const { sseStatus } = device.connection;

  let interactions = $state.raw<Interaction[]>([]);
  const dismissed = new SvelteSet<string>();
  let error = $state<string | null>(null);
  let lastToastedError: string | null = null;
  let mounted = $state(false);
  let generation = 0;
  let activeSession = "";
  let refreshRunning = false;
  let refreshQueued = false;

  async function refresh() {
    refreshQueued = true;
    if (refreshRunning) return;
    refreshRunning = true;
    try {
      while (refreshQueued && mounted) {
        refreshQueued = false;
        const current = generation;
        const session = sessionId();
        if (!session) continue;
        try {
          const snapshot = await listPendingInteractions(session);
          if (current === generation) {
            interactions = snapshot;
            error = null;
          }
        } catch (cause) {
          if (current === generation && connection.current === "open")
            error = cause instanceof Error ? cause.message : String(cause);
        }
      }
    } finally {
      refreshRunning = false;
    }
  }

  function notifyFailure(description: string) {
    toast.error(translate("interaction.failed"), { description, duration: 6000 });
  }

  async function respond(interaction: Interaction, key: string) {
    const id = interaction.interaction_id;
    if (dismissed.has(id)) return;
    const current = generation;
    const session = sessionId();
    dismissed.add(id);
    error = null;
    try {
      await respondInteraction(session, id, { option_key: key });
    } catch (cause) {
      if (current !== generation) return;
      let failure = cause;
      if (cause instanceof ApiError && cause.status === 409) {
        try {
          const result = await getInteraction(session, id);
          if (current !== generation) return;
          if (result.state !== "pending") {
            if (result.state === "expired") notifyFailure(translate("interaction.unavailable"));
            return;
          }
        } catch (readError) {
          if (current !== generation) return;
          failure = readError;
        }
      }
      if (!interactions.some((item) => item.interaction_id === id))
        interactions = [...interactions, interaction];
      dismissed.delete(id);
      notifyFailure(failure instanceof Error ? failure.message : String(failure));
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
      error = null;
      void refresh();
    });
  });
  const connection = fromStore(sseStatus);
  $effect(() => {
    if (mounted && connection.current === "open") untrack(refresh);
  });

  onMount(() => {
    mounted = true;
    const unsubscribe = subscribeDashboardEvents((event) => {
      if (
        event.kind === "interactions_resync" ||
        (event.kind === "interaction_changed" && event.session_id === sessionId())
      )
        void refresh();
    });
    const visible = () => {
      if (document.visibilityState === "visible") void refresh();
    };
    document.addEventListener("visibilitychange", visible);
    window.addEventListener("pageshow", visible);
    return () => {
      mounted = false;
      generation += 1;
      unsubscribe();
      document.removeEventListener("visibilitychange", visible);
      window.removeEventListener("pageshow", visible);
    };
  });

  return {
    get interactions() {
      return interactions.filter((item) => !dismissed.has(item.interaction_id));
    },
    get error() {
      return error;
    },
    respond,
  };
}
