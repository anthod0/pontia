import type { TopicStatus } from "@pontia/cowork-contract/dto";
import type { WsServerEvent } from "@pontia/cowork-contract/ws";
import { assertOwnershipCapacity } from "../directory";
import * as files from "./files";
import type { FileInput } from "../validation";
import type { PresencePreference } from "@pontia/cowork-contract/enums";
import { DurableObject } from "cloudflare:workers";
import { v7 } from "uuid";
import { domainError, fail, type Actor, type Env } from "../types";
import type { DeviceBot, DeviceBotChange, ReturnInput } from "@pontia/cowork-contract/rpc";
import type {
  BotInput,
  ContextInput,
  Delivery,
  MessageInput,
  Paging,
  Receipt,
} from "../validation";
import * as invites from "./invites";
import { deleteAvatar, replacedAvatar, uploadAvatar } from "./avatar";
import { markDeleted, destroyTeam } from "./delete-team";
import { AlarmScheduler } from "./alarm-scheduler";
import { Outbox } from "./outbox";
import { migrate } from "./schema";
import * as bots from "./bots";
import * as topics from "./topics";
import { recentTopics } from "./topic-queries";
import type { TopicInput } from "../validation";
import * as channels from "./channels";
import * as governance from "./governance";
import { lazyRefreshProfile, assertActiveMember, assertOwner } from "./permissions";
import { RealtimeHub } from "./realtime-hub";
import { editMessage, deleteMessage, listMessages, sendMessage } from "./messages";
import {
  requestContext,
  reserveReturnFiles,
  closeRequest,
  dismiss,
  publish,
  receipt,
  verify,
  withdraw,
} from "./requests";

export class TeamDurableObject extends DurableObject<Env> {
  private hub: RealtimeHub;
  private out: Outbox;
  private alarms: AlarmScheduler;
  private cleaningFiles = new Map<string, Promise<void>>();
  private flushTask?: Promise<void>;
  private sql: SqlStorage;
  private hasSchema: boolean;
  private deletion?: Promise<void>;
  private deletingTeamId?: string;
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    ctx.setWebSocketAutoResponse(
      new WebSocketRequestResponsePair('{"type":"ping"}', '{"type":"pong"}'),
    );
    this.hub = new RealtimeHub(ctx);
    this.sql = ctx.storage.sql;
    this.hasSchema = !!this.sql.exec("SELECT 1 FROM sqlite_master WHERE name='team_meta'").toArray()
      .length;
    this.out = new Outbox(ctx.storage, env.DB);
    this.alarms = new AlarmScheduler(ctx.storage, () => this.hub.nextExpiry());
    if (this.hasSchema) {
      ctx.blockConcurrencyWhile(async () => {
        await migrate(ctx.storage);
        this.hub.restorePresence();
        this.deletingTeamId = this.sql
          .exec<{ team_id: string }>("SELECT team_id FROM team_meta WHERE status='deleted'")
          .toArray()[0]?.team_id;
        if (
          !this.deletingTeamId &&
          this.sql
            .exec("SELECT 1 FROM d1_sync_outbox WHERE dead_letter_at IS NULL LIMIT 1")
            .toArray().length
        )
          ctx.waitUntil(this.alarms.schedule(true));
      });
    }
  }
  private user(actor: Actor) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    lazyRefreshProfile(this.sql, actor);
    return actor.userId;
  }
  private emit(event: WsServerEvent & { sync_seq: number }) {
    if (event.type === "inbox.updated" || event.type === "attention.updated") {
      const uid = String(event.owner_user_id ?? event.user_id);
      this.hub.sendToUsers([uid], event);
    } else if ("channel_id" in event && typeof event.channel_id === "string") {
      this.hub.broadcastToChannel(this.sql, event.channel_id, event);
    } else {
      this.hub.sendToUsers(this.hub.connectedUserIds(), event);
    }
  }
  override async fetch(request: Request) {
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket")
      return new Response(null, { status: 426 });
    const uid = request.headers.get("X-Cowork-User-Id");
    if (!uid) return new Response(null, { status: 403 });
    if (!this.hasSchema || this.deletingTeamId) return new Response(null, { status: 404 });
    const profile = (header: string) => {
      const value = request.headers.get(header);
      return value === null ? null : decodeURIComponent(value);
    };
    const actor = {
      userId: uid,
      displayName: profile("X-Cowork-Display-Name"),
      avatarUrl: profile("X-Cowork-Avatar-Url"),
    };
    let response: Response;
    try {
      response = this.hub.acceptMemberSocket(actor);
    } catch (error) {
      const failure = domainError(error);
      if (failure?.error === "forbidden" || failure?.error === "team_archived")
        return new Response(null, { status: 403 });
      throw error;
    }
    this.user(actor);
    await this.alarms.schedule();
    if (this.hasSchema && !this.deletingTeamId) this.hub.publishPresence();
    return response;
  }
  override async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer) {
    this.hub.handleClientMessage(ws, message);
  }
  override async webSocketClose(ws: WebSocket, code: number, reason: string) {
    if (code === 1005 || code === 1006) ws.close();
    else ws.close(code, reason);
    if (this.hasSchema && !this.deletingTeamId) this.hub.publishPresence();
  }
  override async webSocketError(ws: WebSocket) {
    ws.close(1011, "socket_error");
    if (this.hasSchema && !this.deletingTeamId) this.hub.publishPresence();
  }
  private flush() {
    this.flushTask = this.out.flush(async () => {
      if (!this.deletingTeamId) await this.alarms.schedule();
    });
    this.ctx.waitUntil(this.flushTask);
  }
  private write<T>(
    change: (events: WsServerEvent[]) => T,
    afterCommit?: () => void | Promise<void>,
    filesChanged = false,
  ) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    const events: WsServerEvent[] = [];
    const { enqueued, requestChanges } = this.out;
    const result = this.ctx.storage.transactionSync(() => {
      this.sql.exec(
        "UPDATE team_meta SET sync_epoch=sync_epoch+1,updated_at=? WHERE id=1",
        new Date().toISOString(),
      );
      const result = change(events);
      if (!this.hub.connectedUserIds().length) return result;
      // Include indirect changes, such as pending requests closed by a channel archive.
      const inboxUpdates = new Set(
        events.filter((e) => e.type === "inbox.updated").map((e) => e.request_id),
      );
      for (const row of this.sql.exec<{
        request_id: string;
        channel_id: string;
        owner_user_id: string;
        status: string;
        close_reason: string | null;
        latest_message_version: number;
      }>(
        `SELECT r.id AS request_id, channel_id, r.owner_user_id, r.status, close_reason, latest_message_version
          FROM inbox_requests r,team_meta t WHERE state_sync_seq=t.sync_epoch AND t.status='active'`,
      )) {
        const { owner_user_id, ...card } = row;
        events.push({ type: "request.updated", ...card });
        if (!inboxUpdates.has(card.request_id))
          events.push({ type: "inbox.updated", owner_user_id, request_id: card.request_id });
      }
      return result;
    });
    const cleanup = afterCommit?.();
    if (cleanup) this.ctx.waitUntil(cleanup);
    if (enqueued !== this.out.enqueued) this.flush();
    if (filesChanged || requestChanges !== this.out.requestChanges)
      this.ctx.waitUntil(this.alarms.schedule());
    if (events.length) {
      const { sync_seq } = this.sql
        .exec<{ sync_seq: number }>("SELECT sync_epoch AS sync_seq FROM team_meta")
        .one();
      for (const event of events) this.emit({ ...event, sync_seq });
    }
    return result;
  }
  async initialize(actor: Actor, id: string, name: string, slug: string) {
    if (!this.hasSchema) {
      await this.ctx.blockConcurrencyWhile(async () => {
        await migrate(this.ctx.storage);
        this.hasSchema = true;
      });
    }
    return this.write(() => {
      this.sql.exec(
        "INSERT INTO team_meta(id,team_id,slug,name,owner_user_id,sync_epoch) VALUES(1,?,?,?,?,1)",
        id,
        slug,
        name,
        actor.userId,
      );
      invites.addMember(this.sql, actor, "owner", null);
      this.sql.exec(
        "INSERT INTO channels(id,slug,name,created_by,is_default) VALUES(?,'general','general',?,1)",
        v7(),
        actor.userId,
      );
      return { id, name, slug, channel_id: invites.joinGeneral(this.out, actor.userId) };
    });
  }
  creationResult() {
    if (!this.hasSchema) return null;
    return (
      this.sql
        .exec<{ id: string; name: string; slug: string; channel_id: string }>(
          "SELECT t.team_id AS id,t.name,t.slug,c.id AS channel_id FROM team_meta t,channels c WHERE c.is_default=1",
        )
        .toArray()[0] ?? null
    );
  }
  createInvite(
    actor: Actor,
    code: string,
    max: number | null,
    expires: string | null,
    label: string | null,
    allowPermanentInvites: boolean,
  ) {
    return this.write(() =>
      invites.createInvite(
        this.out,
        this.user(actor),
        code,
        max,
        expires,
        label,
        allowPermanentInvites,
      ),
    );
  }
  preview(code: string, maxMembers: number, actor?: Actor) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    return invites.preview(this.sql, code, maxMembers, actor && this.user(actor));
  }
  join(actor: Actor, code: string, maxMembers: number) {
    return this.write((events) => {
      this.user(actor);
      return invites.join(this.out, actor, code, maxMembers, events);
    });
  }
  members(actor: Actor) {
    const user = this.user(actor);
    assertActiveMember(this.sql, user);
    return {
      members: this.sql
        .exec<{
          user_id: string;
          display_name: string | null;
          avatar_url: string | null;
          role: string;
        }>(
          "SELECT user_id,display_name,avatar_url,role FROM team_members WHERE status='active' ORDER BY joined_at,user_id",
        )
        .toArray(),
      bots: bots.listTeamBots(this.sql),
    };
  }
  setPresence(actor: Actor, preference: PresencePreference) {
    return this.hub.setPresence(this.user(actor), preference);
  }
  snapshot(actor: Actor, cid?: string, includeFeed = true) {
    return governance.buildSnapshot(
      this.sql,
      this.user(actor),
      cid,
      this.hub.onlineUserIds(),
      includeFeed,
    );
  }
  listInvites(actor: Actor) {
    return governance.listInvites(this.sql, this.user(actor));
  }
  listChannels(actor: Actor) {
    return {
      channels: channels.listChannels(this.sql, this.user(actor)),
      recent_topics: recentTopics(this.sql),
    };
  }
  createTopic(actor: Actor, cid: string, input: TopicInput) {
    return this.write(
      (events) => topics.createTopic(this.out, this.user(actor), cid, input, events),
      undefined,
      "attachment_ids" in input && !!input.attachment_ids?.length,
    );
  }
  listTopics(
    actor: Actor,
    cid: string,
    page: { limit: number; cursor?: string; status?: TopicStatus },
  ) {
    return topics.listTopics(this.sql, this.user(actor), cid, page.limit, page.cursor, page.status);
  }
  topicDetail(actor: Actor, id: string) {
    return topics.topicDetail(this.sql, this.user(actor), id);
  }
  getMyDefaultBot(actor: Actor) {
    return bots.getMyDefaultBot(this.sql, this.user(actor));
  }
  messages(actor: Actor, cid: string, p: Paging) {
    return listMessages(this.sql, this.user(actor), cid, p);
  }
  reserveFile(actor: Actor, cid: string, input: FileInput, quota: number) {
    return this.write(
      () => files.reserve(this.sql, this.user(actor), cid, input, quota),
      undefined,
      true,
    );
  }
  readFile(user: string, id: string) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    return files.access(this.sql, user, id, "read");
  }
  async authorizeUpload(user: string, id: string) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    const file = files.access(this.sql, user, id, "put");
    const cleanup = this.cleaningFiles.get(file.r2_key);
    if (!cleanup) return file;
    await cleanup;
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    return files.access(this.sql, user, id, "put");
  }
  async completeUpload(
    user: string,
    id: string,
    key: string,
    info: Pick<files.FileRow, "width" | "height" | "content_type">,
  ) {
    try {
      return this.write(
        () => {
          files.access(this.sql, user, id, "put");
          const row = this.sql
            .exec<files.FileRow>(
              "UPDATE team_files SET status='uploaded',content_type=?,width=?,height=? WHERE id=? RETURNING *",
              info.content_type,
              info.width,
              info.height,
              id,
            )
            .one();
          return { ...files.metadata(row), status: row.status };
        },
        undefined,
        true,
      );
    } catch (error) {
      // Cancellation or team deletion can finish while the request is streaming.
      await this.cleanKeys([key]);
      throw error;
    }
  }
  private async cleanKeys(keys: string[]) {
    if (!keys.length) return;
    // A new upload of the same content must follow any outstanding R2 deletion.
    const previous = keys.map((key) => this.cleaningFiles.get(key));
    const cleanup = Promise.allSettled(previous).then(() =>
      files.cleanUnusedKeys(this.hasSchema ? this.sql : null, this.env, keys),
    );
    for (const key of keys) this.cleaningFiles.set(key, cleanup);
    try {
      await cleanup;
    } finally {
      for (const key of keys)
        if (this.cleaningFiles.get(key) === cleanup) this.cleaningFiles.delete(key);
    }
  }
  deleteFile(actor: Actor, id: string) {
    let key: string;
    return this.write(
      () => {
        key = files.access(this.sql, this.user(actor), id, "delete").r2_key;
        this.sql.exec("DELETE FROM team_files WHERE id=?", id);
        return { id };
      },
      () => this.cleanKeys([key]),
      true,
    );
  }
  uploadAvatar(actor: Actor, buffer: ArrayBuffer) {
    assertOwner(this.sql, this.user(actor));
    return uploadAvatar(this.sql, this.env, buffer, (url) =>
      this.updateTeam(actor, { avatar_url: url }),
    );
  }
  updateTeam(actor: Actor, input: Parameters<typeof governance.updateTeamMeta>[2]) {
    let oldAvatar: ReturnType<typeof replacedAvatar>;
    return this.write(
      (events) => {
        if (input.avatar_url !== undefined) {
          oldAvatar = replacedAvatar(this.sql, this.env.PUBLIC_FILES_ORIGIN, input.avatar_url);
        }
        const result = governance.updateTeamMeta(this.out, this.user(actor), input);
        events.push({ type: "team.updated" });
        return result;
      },
      () => {
        if (oldAvatar) return deleteAvatar(this.env, oldAvatar);
      },
    );
  }
  dismissOnboarding(actor: Actor) {
    return this.write((events) => {
      const result = governance.dismissOnboarding(this.out, this.user(actor));
      events.push({ type: "team.updated" });
      return result;
    });
  }
  async transferOwner(actor: Actor, uid: string) {
    governance.assertOwnershipTransfer(this.sql, this.user(actor), uid);
    await assertOwnershipCapacity(this.env.DB, uid);
    return this.write((events) => {
      const result = governance.transferOwner(this.out, this.user(actor), uid);
      events.push({ type: "owner.transferred", owner_user_id: uid });
      return result;
    });
  }
  leaveTeam(actor: Actor) {
    return this.write(
      (events) => {
        const result = governance.leaveTeam(this.out, this.user(actor));
        events.push({ type: "member.left", user_id: actor.userId });
        return result;
      },
      () => this.hub.disconnectUser(actor.userId),
    );
  }
  removeMember(actor: Actor, uid: string) {
    return this.write(
      (events) => {
        const result = governance.removeMember(this.out, this.user(actor), uid);
        events.push({ type: "member.removed", user_id: uid });
        return result;
      },
      () => this.hub.disconnectUser(uid),
    );
  }
  archiveTeam(actor: Actor) {
    return this.write(
      () => governance.archiveTeam(this.out, this.user(actor)),
      () => this.hub.disconnectAll(),
    );
  }
  async deleteTeam(actor: Actor) {
    const teamId = markDeleted(this.sql, this.user(actor));
    this.deletingTeamId = teamId;
    this.alarms.stop();
    await this.ctx.storage.setAlarm(Date.now() + 2000);
    await this.finishDeletion(teamId);
    return { disconnectAll: true };
  }
  private finishDeletion(teamId: string) {
    this.deletion ??= (async () => {
      this.hub.disconnectAll();
      await this.flushTask;
      if (await destroyTeam(this.ctx.storage, this.env, teamId)) this.hasSchema = false;
    })().finally(() => {
      this.deletion = undefined;
    });
    return this.deletion;
  }
  revokeInvite(actor: Actor, iid: string) {
    return this.write(() => governance.revokeInvite(this.out, this.user(actor), iid));
  }
  createChannel(actor: Actor, input: Parameters<typeof channels.createChannel>[2]) {
    return this.write((events) => {
      const { channel, event } = channels.createChannel(this.out, this.user(actor), input);
      if (event) events.push(event);
      return channel;
    });
  }
  updateChannel(actor: Actor, cid: string, input: Parameters<typeof channels.updateChannel>[3]) {
    return this.write((events) => {
      const { channel, event } = channels.updateChannel(this.out, this.user(actor), cid, input);
      if (event) events.push(event);
      return channel;
    });
  }
  reopenTopic(actor: Actor, cid: string) {
    return this.write((events) => {
      const { channel, event } = channels.reopenTopic(this.out, this.user(actor), cid);
      events.push(event);
      return channel;
    });
  }
  archiveChannel(actor: Actor, cid: string) {
    return this.write((events) => {
      const result = channels.archiveChannel(this.out, this.user(actor), cid);
      events.push(...result.events);
      return result.channel;
    });
  }
  createOrGetDm(actor: Actor, peer: string) {
    return this.write((events) => {
      const { channel, event } = channels.createOrGetDm(this.out, this.user(actor), peer);
      if (event) events.push(event);
      return channel;
    });
  }
  markChannelRead(actor: Actor, cid: string, seq: number) {
    return this.write((events) => {
      const result = channels.markChannelRead(this.out, this.user(actor), cid, seq);
      events.push({ type: "attention.updated", user_id: actor.userId, channel_id: cid, ...result });
      return result;
    });
  }
  addBot(actor: Actor, input: BotInput) {
    return this.write((events) => {
      const { bot, event } = bots.addTeamBot(this.out, this.user(actor), input);
      if (event) events.push(event);
      return bot;
    });
  }
  removeBot(actor: Actor, bid: string) {
    return this.write((events) => {
      const { event, ...result } = bots.removeTeamBot(this.out, this.user(actor), bid);
      if (event) events.push(event);
      return result;
    });
  }
  setMyDefaultBot(actor: Actor, input: BotInput | { bot: null }) {
    return this.write(() => bots.setMyDefaultBot(this.out, this.user(actor), input));
  }
  send(actor: Actor, cid: string, input: MessageInput) {
    return this.write(
      (events) => {
        const { wsEvents, ...result } = sendMessage(this.out, this.user(actor), cid, input);
        events.push(...wsEvents);
        return result;
      },
      undefined,
      !!input.attachment_ids?.length,
    );
  }
  editMessage(actor: Actor, cid: string, mid: string, body: string) {
    return this.write((events) => {
      const { wsEvents, ...result } = editMessage(this.out, this.user(actor), cid, mid, body);
      events.push(...wsEvents);
      return result;
    });
  }
  deleteMessage(actor: Actor, cid: string, mid: string) {
    let keys: string[] = [];
    return this.write(
      (events) => {
        keys = this.sql
          .exec<{ r2_key: string }>(
            "DELETE FROM team_files WHERE message_id=? RETURNING r2_key",
            mid,
          )
          .toArray()
          .map((f) => f.r2_key);
        const result = deleteMessage(this.out, this.user(actor), cid, mid);
        events.push({ type: "message.deleted", channel_id: cid, message_id: mid });
        return result;
      },
      () => this.cleanKeys(keys),
    );
  }
  verifyDelivery(actor: Actor, rid: string, input: Delivery) {
    return this.write(() => verify(this.out, this.user(actor), rid, input));
  }
  recordReceipt(actor: Actor, rid: string, input: Receipt) {
    return this.write(() => receipt(this.out, this.user(actor), rid, input));
  }
  dismiss(actor: Actor, rid: string, reason: string | null) {
    return this.write(() => dismiss(this.out, this.user(actor), rid, reason));
  }
  withdraw(actor: Actor, rid: string) {
    return this.write(() => withdraw(this.out, this.user(actor), rid));
  }
  async applyDeviceBotChange(bot: DeviceBot, change: DeviceBotChange) {
    if (change.kind === "delete") {
      await this.unbindDeviceBots(bot.deviceId, bot.userId, bot.localBotId);
      return;
    }
    return this.write((events) => {
      const bound = this.sql
        .exec<{ id: string }>(
          `SELECT b.id FROM team_bots b,team_meta t WHERE b.owner_user_id=? AND device_id=? AND local_bot_id=? AND t.status='active'
         AND (is_team_member=1 OR is_default_for_owner=1)`,
          bot.userId,
          bot.deviceId,
          bot.localBotId,
        )
        .toArray()[0];
      if (!bound) return;
      const event =
        change.kind === "metadata"
          ? bots.updateDeviceBotMetadata(this.out, bound.id, change.metadata)
          : bots.updateBotWorkStatus(this.sql, bot.userId, bound.id, change.workStatus).event;
      if (event) events.push(event);
    });
  }
  unbindDeviceBots(deviceId: string, userId: string, localBotId?: string) {
    return this.write((events) => {
      const result = bots.unbindDeviceBots(this.out, deviceId, userId, localBotId);
      for (const bot_id of result.publicBotIds) events.push({ type: "bot.removed", bot_id });
      return result;
    });
  }
  requestContext(input: ContextInput) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    return requestContext(this.sql, input);
  }
  reserveReturnFiles(user: string, id: string, inputs: FileInput[], quota: number) {
    return this.write(
      () => reserveReturnFiles(this.sql, user, id, inputs, quota),
      undefined,
      inputs.length > 0,
    );
  }
  publishReturn(input: ReturnInput) {
    return this.write((events) => {
      const result = publish(this.out, input);
      const created = this.sql
        .exec<{ channel_id: string }>(
          "SELECT channel_id FROM messages WHERE id=? AND created_epoch=(SELECT sync_epoch FROM team_meta)",
          result.id,
        )
        .toArray()[0];
      if (created)
        events.push({
          type: "message.created",
          channel_id: created.channel_id,
          message_id: result.id,
          ...result,
        });
      return result;
    });
  }
  override async alarm() {
    if (!this.hasSchema) return;
    this.hub.closeExpired();
    const deleting = this.deletingTeamId;
    if (deleting) {
      await this.ctx.storage.setAlarm(Date.now() + 60_000);
      return this.finishDeletion(deleting);
    }
    let keys: string[] = [];
    this.write(
      () => {
        keys = this.sql
          .exec<{ r2_key: string }>(
            `DELETE FROM team_files WHERE id IN (SELECT id FROM team_files WHERE
      (status='init' AND created_at<=?) OR (status='uploaded' AND created_at<=?) LIMIT 100) RETURNING r2_key`,
            files.cutoff("init"),
            files.cutoff("uploaded"),
          )
          .toArray()
          .map((f) => f.r2_key);
        for (const r of this.sql
          .exec<{ id: string }>(
            "SELECT id FROM inbox_requests WHERE status='pending' AND expires_at<=? LIMIT 50",
            new Date().toISOString(),
          )
          .toArray())
          closeRequest(this.out, r.id, "timeout");
      },
      () => this.cleanKeys(keys),
    );
    this.flush();
    await this.flushTask;
    if (!this.deletingTeamId) await this.alarms.schedule();
  }
}
