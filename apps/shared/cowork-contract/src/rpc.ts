import type { MessageAttachment } from "./dto";
import type { BotWorkStatus } from "./enums";
export type DeviceBot = { userId: string; deviceId: string; localBotId: string };
export type BotMetadata = {
  displayName?: string;
  description?: string | null;
  avatarShape?: string;
  avatarColor?: string;
};
export type DeviceBotChange =
  | { kind: "status"; workStatus: BotWorkStatus | "archived" }
  | { kind: "metadata"; metadata: BotMetadata }
  | { kind: "delete" };
export interface UserDevice {
  deviceId: string;
  userId: string;
}

export interface ReturnInput {
  userId: string;
  requestId: string;
  body: string;
  attachmentIds?: string[];
}
export type DeviceBotStatusInput = DeviceBot & { workStatus: unknown };
export type DeviceBotMetadataInput = DeviceBot & Partial<Record<keyof BotMetadata, unknown>>;
export type PublishReturnInput = {
  userId: string;
  requestId: unknown;
  body: unknown;
  attachmentIds?: unknown;
};
export interface ReturnUploadInput {
  userId: string;
  requestId: unknown;
  files: unknown;
}
export interface ReturnUploadGrant {
  file_id: string;
  deduplicated: boolean;
  upload_url: string | null;
  expires_at?: string;
  file?: MessageAttachment;
}
export interface RpcStatus {
  status: number;
}
export interface DeviceUnbindResult {
  failedTeamIds: string[];
}
export interface RpcFailure extends RpcStatus {
  error: string;
}
export type ReturnUploadResult = { status: 200; uploads: ReturnUploadGrant[] } | RpcFailure;
export type PublishReturnResult =
  | { status: 200; id: string; seq: number; attachments?: { id: string; sha256: string }[] }
  | RpcFailure;
export type ContextMessage = {
  id: string;
  sender: string;
  created_at: string;
  body: string;
};
export interface CoworkInternalRpc {
  requestContext(input: {
    userId: string;
    requestId: unknown;
    limit?: unknown;
    before?: unknown;
  }): Promise<
    | { status: 200; messages: ContextMessage[]; has_more: boolean; next_before: string | null }
    | RpcFailure
  >;
  updateDeviceBotStatus(input: DeviceBotStatusInput): Promise<RpcStatus>;
  updateDeviceBotMetadata(input: DeviceBotMetadataInput): Promise<RpcStatus>;
  deleteDeviceBot(input: DeviceBot): Promise<RpcStatus>;
  heartbeat(input: UserDevice): Promise<
    | RpcFailure
    | {
        status: 200;
        active: boolean;
        bound_local_bot_ids: string[];
        heartbeat_secs: number;
        lease_ttl_secs: number;
      }
  >;
  notifyTeamsDeviceRemoved(input: UserDevice): Promise<DeviceUnbindResult>;
  createReturnUploadGrants(input: ReturnUploadInput): Promise<ReturnUploadResult>;
  publishReturn(input: PublishReturnInput): Promise<PublishReturnResult>;
}
