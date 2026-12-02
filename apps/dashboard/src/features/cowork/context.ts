import { createContext } from "svelte";
import type { DashboardHost } from "../../device/hostContext";
import type { InboxItem, RequestCard } from "./types";
import { scopedKey, readStored } from "$lib/storage";

export class CoworkError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

export const [useCowork, provideCowork] = createContext<{
  cowork<T>(path: string, body?: object): Promise<T>;
  deliver(host: DashboardHost, item: InboxItem, card: RequestCard): Promise<void>;
  profile(signal: AbortSignal): Promise<{ displayName: string | null }>;
  readonly userId: string | null;
}>();

export function receiptKey(id: string) {
  return scopedKey("pontia.coworkReceipt", id);
}

export function hasReceipt(id: string) {
  return !!readStored(receiptKey(id));
}
