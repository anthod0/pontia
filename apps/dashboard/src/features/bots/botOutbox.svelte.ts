import { SvelteMap } from "svelte/reactivity";
import { compareBotEntries } from "$lib/botTimeline.svelte";
import { ApiError } from "../../api/errors";
import type { BotMessage, FailureInfo } from "../../api/types";
import type { BotQuote } from "$lib/botQuote";

type Draft = { content: string; quote: BotQuote | null; topic: string | null };
type Delivery = BotMessage & { delivery?: string };
type Item = Draft & { row: BotMessage; failures: number };

type Attempt = {
  item: Item;
  confirmedId?: string;
  previousTail?: { id: string; created_at: string };
};

export function sendFailure(error: unknown): FailureInfo {
  const http = error instanceof ApiError && error.status >= 400;
  return {
    category: http ? "unknown" : "network",
    code: http ? String(error.status) : undefined,
    retryable: true,
    summary:
      error instanceof Error || error instanceof DOMException ? error.message : String(error),
  };
}

export class BotOutbox {
  items = $state.raw<Item[]>([]);
  private readonly before = new Map<string, string>();
  private aliases = new SvelteMap<string, string>();
  private queues = new Map<string | null, Promise<void>>();
  private active = new SvelteMap<string | null, Attempt>();

  constructor(
    private readonly tail: (topic: string | null) => Attempt["previousTail"],
    private readonly post: (item: Item) => Promise<Delivery>,
    private readonly delivered: (
      message: Delivery,
      topic: string | null,
      alreadyVisible: boolean,
      failures: number,
    ) => void,
  ) {}

  posting(id: string, topic: string | null) {
    return this.active.get(topic)?.item.row.id === id;
  }

  key = (id: string) => this.aliases.get(id) ?? id;

  observe(message: BotMessage, topic: string | null) {
    if (message.kind !== "user_input" || this.aliases.has(message.id)) return false;
    const attempt = this.active.get(topic);
    if (!attempt || attempt.confirmedId || attempt.item.row.content !== message.content)
      return false;
    const previous = attempt.previousTail;
    // Refreshes and updates to historical rows can contain an older identical input.
    if (previous && compareBotEntries(message, previous) <= 0) return false;
    attempt.confirmedId = message.id;
    this.confirm(attempt.item, message.id);
    return true;
  }

  withLocalRows<T extends { id: string }>(rows: T[], topic: string | null) {
    const result: (T | (BotMessage & { membership: "reply" }))[] = [...rows];
    for (const item of this.items) {
      if (item.topic !== topic) continue;
      const local = { ...item.row, membership: "reply" as const };
      const anchor = this.before.get(item.row.id);
      const index = anchor ? result.findIndex((row) => row.id === anchor) : -1;
      if (index < 0) result.push(local);
      else result.splice(index, 0, local);
    }
    return result;
  }

  private confirm(item: Item, id: string) {
    // Older failed rows keep their position when a later send succeeds.
    for (const earlier of this.items.slice(0, Math.max(0, this.items.indexOf(item)))) {
      if (earlier.topic === item.topic && !this.before.has(earlier.row.id))
        this.before.set(earlier.row.id, id);
    }
    this.aliases.set(id, item.row.id);
    this.remove(item.row.id);
  }

  remove(id: string) {
    this.before.delete(id);
    this.items = this.items.filter((item) => item.row.id !== id);
  }

  send(draft: Draft, body: string) {
    const row: BotMessage = {
      id: "local:" + crypto.randomUUID(),
      created_at: new Date().toISOString(),
      kind: "user_input",
      status: "normal",
      content: body,
      no_reply: false,
    };
    const item = { ...draft, row, failures: 0 };
    this.items = [...this.items, item];
    this.enqueue(item);
  }

  retry(item: Item) {
    if (item.row.status !== "failed") return;
    const next: Item = { ...item, row: { ...item.row, status: "normal", failure: null } };
    this.items = this.items.map((current) => (current === item ? next : current));
    this.enqueue(next);
  }

  private enqueue(item: Item) {
    const topic = item.topic;
    const operation = (this.queues.get(topic) ?? Promise.resolve()).then(async () => {
      const attempt: Attempt = { item, previousTail: this.tail(topic) };
      this.active.set(topic, attempt);
      try {
        const message = await this.post(item);
        const alreadyVisible = attempt.confirmedId === message.id;
        if (!alreadyVisible) {
          // The POST disambiguates identical inputs from concurrent clients.
          if (attempt.confirmedId) {
            this.aliases.delete(attempt.confirmedId);
            for (const [localId, anchor] of this.before)
              if (anchor === attempt.confirmedId) this.before.set(localId, message.id);
          }
          this.confirm(item, message.id);
        }
        this.delivered(message, topic, alreadyVisible, item.failures);
      } catch (error) {
        const failure = sendFailure(error);
        this.items = this.items.map((current) =>
          current === item
            ? {
                ...item,
                failures: item.failures + 1,
                row: { ...item.row, status: "failed", failure },
              }
            : current,
        );
      } finally {
        this.active.delete(topic);
        if (this.queues.get(topic) === operation) this.queues.delete(topic);
      }
    });
    this.queues.set(topic, operation);
  }
}
