import type { DashboardStreamEvent } from "../api/types";

type RefreshOptions = {
  delayMs?: number;
  getSelectedSessionId: () => string | null;
  refreshSession: (sessionId: string) => Promise<unknown>;
};

export function createDashboardRefreshScheduler(options: RefreshOptions) {
  const delayMs = options.delayMs ?? 250;
  let pending = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | null = null;
  let flushing = false;

  function clearTimer(): void {
    if (timer) {
      clearTimeout(timer);
      timer = null;
    }
  }

  function schedule(): void {
    if (timer || flushing) return;
    timer = setTimeout(() => {
      timer = null;
      void flushNow();
    }, delayMs);
  }

  async function flushNow(): Promise<void> {
    clearTimer();
    if (flushing) return;
    if (pending.size === 0) return;

    flushing = true;
    const batch = pending;
    pending = new Set<string>();

    try {
      const refreshes: Promise<unknown>[] = [];
      for (const sessionId of batch) {
        if (sessionId === options.getSelectedSessionId())
          refreshes.push(options.refreshSession(sessionId));
      }
      await Promise.allSettled(refreshes);
    } finally {
      flushing = false;
      if (pending.size > 0) schedule();
    }
  }

  function handleEvent(streamEvent: DashboardStreamEvent): void {
    if (streamEvent.kind !== "session_event") return;

    const selected = options.getSelectedSessionId();
    if (selected && streamEvent.event.session_id === selected) {
      pending.add(selected);
      schedule();
    }
  }

  function reset(): void {
    clearTimer();
    pending = new Set<string>();
  }

  return { handleEvent, flushNow, reset };
}
