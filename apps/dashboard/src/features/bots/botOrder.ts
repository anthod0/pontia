import { PersistedState } from "../../lib/storage/persistedState.svelte";
import { scopedKey } from "../../lib/storage/webStorage";
import type { Bot } from "../../api/types";

export class BotOrder {
  private readonly ids: PersistedState<string[]>;

  constructor(deviceId: string) {
    this.ids = new PersistedState<string[]>(scopedKey("pontia.botOrder", deviceId), [], {
      parse(saved) {
        const ids: unknown = JSON.parse(saved);
        return Array.isArray(ids) && ids.every((id) => typeof id === "string") ? ids : undefined;
      },
      stringify: (ids) => (ids.length ? JSON.stringify(ids) : null),
    });
  }

  sorted(bots: Bot[]): Bot[] {
    const remaining = new Map(bots.map((bot) => [bot.bot_id, bot]));
    const ordered: Bot[] = [];
    for (const id of this.ids.current) {
      const bot = remaining.get(id);
      if (bot) {
        ordered.push(bot);
        remaining.delete(id);
      }
    }
    return ordered.concat([...remaining.values()]);
  }

  prune(bots: Bot[]) {
    const live = new Set(bots.map((bot) => bot.bot_id));
    const kept = this.ids.current.filter((id) => live.has(id));
    if (kept.length !== this.ids.current.length) this.ids.current = kept;
  }

  move(bots: Bot[], source: string, target: string, after: boolean) {
    const ids = bots.map((bot) => bot.bot_id);
    if (source === target || !ids.includes(source) || !ids.includes(target)) return;
    ids.splice(ids.indexOf(source), 1);
    ids.splice(ids.indexOf(target) + Number(after), 0, source);
    for (const [index, id] of this.ids.current.entries()) {
      if (!ids.includes(id)) ids.splice(index, 0, id);
    }
    this.ids.current = ids;
  }
}
