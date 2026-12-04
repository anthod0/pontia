import { createContext } from "svelte";
import type { DashboardHost } from "../../device/hostContext";
import type {
  CoworkOptions,
  CoworkRequest,
  InboxItem,
  RequestCard,
  SelfTriggerRequest,
  TeamWsHandlers,
} from "./types";
import type { createSummaryStore } from "./summaryStore.svelte";
import { scopedKey, readStored } from "$lib/storage";

export class CoworkError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }

  override toString() {
    if (this.message === "team_limit_reached")
      return "You can own up to 3 teams. Transfer ownership or delete a team to create another.";
    return super.toString();
  }
}

export const [useCowork, provideCowork, hasCowork] = createContext<{
  readonly enabled: boolean;
  cowork: CoworkRequest;
  coworkFetch(path: string, body?: object, options?: CoworkOptions): Promise<Response>;
  coworkUpload(
    path: string,
    file: File,
    signal: AbortSignal,
    reserved: (id: string) => void,
    progress: (percent: number) => void,
  ): Promise<void>;
  downloadFile(path: string): Promise<void>;
  deliver(host: DashboardHost, item: InboxItem, card: RequestCard): Promise<string>;
  deliverSelfTrigger(
    host: DashboardHost,
    teamId: string,
    request: SelfTriggerRequest,
  ): Promise<
    { delivered: true; localMessageId: string } | { delivered: false; reason: "offline" | "error" }
  >;
  syncReplyCount(teamId: string, requestId: string, localReplyCount: number): Promise<void>;
  connectTeamWs(teamId: string, handlers: TeamWsHandlers): { close(): void };
  summary: ReturnType<typeof createSummaryStore>;
  profile(signal: AbortSignal): Promise<{ displayName: string | null }>;
  readonly userId: string | null;
}>();

export function tryUseCowork() {
  return hasCowork() ? useCowork() : null;
}

export function receiptKey(id: string) {
  return scopedKey("pontia.coworkReceipt", id);
}

export function hasReceipt(id: string) {
  return !!readStored(receiptKey(id));
}
