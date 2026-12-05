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
  | { kind: "status"; workStatus: BotWorkStatus }
  | { kind: "metadata"; metadata: BotMetadata }
  | { kind: "delete" };
export interface DeviceUnbindInput {
  deviceId: string;
  userId: string;
  targets: { teamId: string; doObjectId: string }[];
}

export interface ReturnInput {
  userId: string;
  requestId: string;
  body: string;
  attachmentIds?: string[];
}
export type DeviceBotStatusInput = DeviceBot & { workStatus: BotWorkStatus };
export type DeviceBotMetadataInput = DeviceBot & BotMetadata;
export interface ReturnUploadInput {
  userId: string;
  requestId: string;
  files: unknown[];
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
export interface CoworkInternalRpc {
  updateDeviceBotStatus(input: DeviceBotStatusInput): Promise<RpcStatus>;
  updateDeviceBotMetadata(input: DeviceBotMetadataInput): Promise<RpcStatus>;
  deleteDeviceBot(input: DeviceBot): Promise<RpcStatus>;
  notifyTeamsDeviceRemoved(input: DeviceUnbindInput): Promise<DeviceUnbindResult>;
  createReturnUploadGrants(input: ReturnUploadInput): Promise<ReturnUploadResult>;
  publishReturn(input: ReturnInput): Promise<PublishReturnResult>;
}
