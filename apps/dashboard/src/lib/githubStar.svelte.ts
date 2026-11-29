import { readable } from "svelte/store";
import { untrack } from "svelte";
import { readStoredWith, writeStored } from "./storage";

export const repositoryUrl = "https://github.com/anthod0/pontia";
const key = "pontia.githubStar";

const states = ["counting", "eligible", "shown", "dismissed", "clicked", "expired"] as const;
type Progress = {
  state: (typeof states)[number];
  sends: number;
  days: string[];
  shownDays: string[];
  skippedDay?: string;
};
const initial: Progress = { state: "counting", sends: 0, days: [], shownDays: [] };
function read() {
  return readStoredWith<Progress>(key, (raw) => {
    const p = JSON.parse(raw);
    if (
      states.includes(p?.state) &&
      Array.isArray(p.days) &&
      Array.isArray(p.shownDays) &&
      Number.isInteger(p.sends)
    )
      return p;
  });
}

function active(p: Progress) {
  return p.state === "eligible" || p.state === "shown";
}

export function localDay(date = new Date()) {
  return [date.getFullYear(), date.getMonth() + 1, date.getDate()].join("-");
}

export const today = readable(localDay(), (set) => {
  let timer: ReturnType<typeof setTimeout>;
  function refresh() {
    clearTimeout(timer);
    const now = new Date();
    set(localDay(now));
    const midnight = new Date(now);
    midnight.setHours(24, 0, 0, 0);
    timer = setTimeout(refresh, midnight.getTime() - now.getTime());
  }
  refresh();
  document.addEventListener("visibilitychange", refresh);
  return () => {
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", refresh);
  };
});

export class StarPromptState {
  #progress = $state.raw(read() ?? initial);
  readonly eligibleOnLoad = active(this.#progress);

  thanks = $state(false);
  get pending() {
    return this.eligibleOnLoad && active(this.#progress);
  }

  sync = (event: StorageEvent) => {
    if (event.key === key || event.key === null) this.#progress = read() ?? initial;
  };

  #update(change: (p: Progress) => Progress) {
    const apply = () => {
      const current = read() ?? untrack(() => this.#progress);
      const next = change(current);
      if (next === current) return;
      writeStored(key, JSON.stringify(next));
      this.#progress = next;
    };
    if (globalThis.navigator?.locks) return navigator.locks.request(key, apply);
    apply();
  }

  recordSend(day = localDay()) {
    return this.#update((p) => {
      if (p.state !== "counting") return p;
      const sends = p.sends + 1;
      const days = p.days.includes(day) || p.days.length >= 3 ? p.days : [...p.days, day];
      return {
        ...p,
        sends,
        days,
        state: sends >= 10 && days.length >= 3 ? "eligible" : "counting",
      };
    });
  }

  available(day: string) {
    const p = this.#progress;
    return (
      this.eligibleOnLoad &&
      active(p) &&
      p.skippedDay !== day &&
      (p.shownDays.length < 3 || p.shownDays.includes(day))
    );
  }

  checkDay(day: string) {
    return this.#update((p) =>
      active(p) && p.shownDays.length >= 3 && !p.shownDays.includes(day)
        ? { ...p, state: "expired" }
        : p,
    );
  }

  skipToday(day = localDay()) {
    return this.#update((p) =>
      (p.state === "counting" || active(p)) && p.skippedDay !== day ? { ...p, skippedDay: day } : p,
    );
  }

  shown(day: string) {
    return this.#update((p) =>
      this.eligibleOnLoad &&
      active(p) &&
      p.skippedDay !== day &&
      !p.shownDays.includes(day) &&
      p.shownDays.length < 3
        ? { ...p, state: "shown", shownDays: [...p.shownDays, day] }
        : p,
    );
  }

  finish(state: "clicked" | "dismissed") {
    return this.#update((p) => (state === "clicked" || active(p) ? { ...p, state } : p));
  }
}

export const githubStar = new StarPromptState();

export function suppressStarPrompt() {
  return today.subscribe((day) => {
    void githubStar.skipToday(day);
  });
}
