type Transition = "suspend" | "wake" | "networkOnline";

class PageLifecycle {
  private listeners = new Set<(event: Transition) => void>();
  private controller?: AbortController;
  suspended = false;

  subscribe(listener: (event: Transition) => void) {
    if (!this.controller) {
      this.controller = new AbortController();
      const { signal } = this.controller;
      this.suspended = document.visibilityState === "hidden";
      const suspend = () => {
        if (this.suspended) return;
        this.suspended = true;
        this.emit("suspend");
      };
      const wake = () => {
        if (!this.suspended || document.visibilityState !== "visible") return;
        this.suspended = false;
        this.emit("wake");
      };
      document.addEventListener(
        "visibilitychange",
        () => (document.visibilityState === "hidden" ? suspend() : wake()),
        { signal },
      );
      document.addEventListener("freeze", suspend, { signal });
      document.addEventListener("resume", wake, { signal });
      window.addEventListener("pagehide", suspend, { signal });
      window.addEventListener("pageshow", wake, { signal });
      window.addEventListener("online", () => this.emit("networkOnline"), { signal });
    }
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
      if (!this.listeners.size) {
        this.controller?.abort();
        this.controller = undefined;
      }
    };
  }

  private emit(event: Transition) {
    for (const listener of this.listeners) listener(event);
  }
}
export const pageLifecycle = new PageLifecycle();

export function retryDelay(attempt: number) {
  return Math.min(500 * 2 ** attempt, 30000);
}
