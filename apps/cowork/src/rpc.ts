import type {
  CoworkInternalRpc as CoworkRpc,
  DeviceBotStatusInput,
  DeviceBotMetadataInput,
  ReturnUploadInput,
  DeviceBot,
  DeviceUnbindInput,
  ReturnInput,
} from "@pontia/cowork-contract/rpc";
import { WorkerEntrypoint } from "cloudflare:workers";
import { fanOutDeviceBot, notifyTeamsDeviceRemoved, requestTeam } from "./directory";
import { returnFiles, returnInput, botMetadataInput, id, parse } from "./validation";
import { domainError, fail, type Env } from "./types";
import { uploadGrant } from "./files/upload-grant";
export class CoworkInternalRpc extends WorkerEntrypoint<Env> implements CoworkRpc {
  updateDeviceBotStatus({ workStatus, ...bot }: DeviceBotStatusInput) {
    return fanOutDeviceBot(this.env, bot, { kind: "status", workStatus });
  }
  async updateDeviceBotMetadata({
    userId,
    deviceId,
    localBotId,
    ...metadata
  }: DeviceBotMetadataInput) {
    const parsed = botMetadataInput.safeParse(metadata);
    if (!parsed.success) return { status: 400, error: "invalid_input" };
    return fanOutDeviceBot(
      this.env,
      { userId, deviceId, localBotId },
      { kind: "metadata", metadata: parsed.data },
    );
  }
  deleteDeviceBot(bot: DeviceBot) {
    return fanOutDeviceBot(this.env, bot, { kind: "delete" });
  }
  notifyTeamsDeviceRemoved(input: DeviceUnbindInput) {
    return notifyTeamsDeviceRemoved(this.env, input);
  }
  async createReturnUploadGrants(input: ReturnUploadInput) {
    try {
      const user = parse(id, input.userId);
      const rid = parse(id, input.requestId);
      const files = parse(returnFiles, input.files);
      for (let i = 0; i < files.length; i++) {
        if (!(await this.env.FILE_INIT_RATE_LIMIT.limit({ key: user })).success)
          fail("rate_limited");
      }
      const { client, quota } = await requestTeam(this.env, rid);
      const rows = await client.reserveReturnFiles(user, rid, files, quota);
      const uploads = await Promise.all(
        rows.map(({ team_id, file }) => uploadGrant(this.env, user, team_id, file, true)),
      );
      return { status: 200 as const, uploads };
    } catch (error) {
      const failure = domainError(error);
      if (failure) return failure;
      throw error;
    }
  }
  async publishReturn(input: ReturnInput) {
    try {
      input = parse(returnInput, input);
      if (!(await this.env.COWORK_RATE_LIMIT.limit({ key: input.userId })).success)
        fail("rate_limited");
      const { client } = await requestTeam(this.env, input.requestId);
      return { status: 200 as const, ...(await client.publishReturn(input)) };
    } catch (error) {
      const failure = domainError(error);
      if (failure) return failure;
      throw error;
    }
  }
}
