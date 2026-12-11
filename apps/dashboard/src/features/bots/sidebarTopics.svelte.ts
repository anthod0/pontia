import { PersistedState, scopedKey } from "$lib/storage";

/** Whether sidebar topic trees list every open topic instead of the first few. */
export const allSidebarTopics = new PersistedState("pontia.sidebarAllTopics", false, {
  parse: (value) => value === "true",
  stringify: String,
});

/** Bots on a device whose sidebar topic tree stays open while another Bot is selected. */
export class PinnedTopicTrees {
  readonly #ids: PersistedState<string[]>;

  constructor(deviceId: string) {
    this.#ids = new PersistedState<string[]>(
      scopedKey("pontia.sidebarPinnedTopicTrees", deviceId),
      [],
      {
        parse(saved) {
          const ids: unknown = JSON.parse(saved);
          return Array.isArray(ids) && ids.every((id) => typeof id === "string") ? ids : undefined;
        },
        stringify: (ids) => (ids.length ? JSON.stringify(ids) : null),
      },
    );
  }

  has(botId: string) {
    return this.#ids.current.includes(botId);
  }

  toggle(botId: string) {
    this.#ids.current = this.has(botId)
      ? this.#ids.current.filter((id) => id !== botId)
      : [...this.#ids.current, botId];
  }
}
