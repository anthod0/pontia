import type { WsServerEvent } from "@pontia/cowork-contract/ws";

export type * from "@pontia/cowork-contract/dto";
export type { PresencePreference } from "@pontia/cowork-contract/enums";
export type { WsServerEvent } from "@pontia/cowork-contract/ws";

export interface CoworkOptions {
  method?: "GET" | "POST" | "PATCH" | "PUT" | "DELETE";
  signal?: AbortSignal;
}

export type CoworkRequest = <T>(path: string, body?: object, options?: CoworkOptions) => Promise<T>;
export interface TeamWsHandlers {
  onEvent(event: WsServerEvent): void;
  onOpen?(): void;
  onClose?(event: CloseEvent): void;
  onMembershipRevoked?(): void;
}
