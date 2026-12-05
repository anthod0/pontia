import { assertOwnershipCapacity } from "../directory";
import * as files from "./files";
import type { FileInput, PresencePreference } from "../validation";
import { DurableObject } from "cloudflare:workers";
import { v7 } from "uuid";
import {
  domainError,
  fail,
  type Actor,
  type Env,
  type BotWorkStatus,
  type DeviceBot,
  type DeviceBotChange,
  type WsServerEvent,
  type ReturnInput,
} from "../types";
import type { BotInput, Delivery, MessageInput, Paging, Receipt } from "../validation";
import { avatarFormat, avatarPrefix, managedAvatarKey } from "../team-avatar";
import { Outbox } from "./outbox";
import { migrate } from "./schema";
import * as bots from "./bots";
import * as channels from "./channels";
import * as governance from "./governance";
import { lazyRefreshProfile, assertActiveMember, assertOwner } from "./permissions";
import { RealtimeHub } from "./realtime-hub";
import { editMessage, deleteMessage, listMessages, sendMessage } from "./messages";
import {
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
  private sql: SqlStorage;
  private hasSchema: boolean;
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
    this.out = new Outbox(ctx.storage, env.DB, () => this.hub.nextExpiry());
    if (this.hasSchema) {
      migrate(ctx.storage);
      this.hub.closeExpired();
      if (ctx.getWebSockets().length && !ctx.storage.kv.get("published_presence"))
        ctx.storage.kv.put("published_presence", this.hub.onlineUserIds());
      this.deletingTeamId = this.sql
        .exec<{ team_id: string }>("SELECT team_id FROM team_meta WHERE status='deleted'")
        .toArray()[0]?.team_id;
      if (
        !this.deletingTeamId &&
        this.sql.exec("SELECT 1 FROM d1_sync_outbox LIMIT 1").toArray().length
      )
        ctx.blockConcurrencyWhile(() => this.out.schedule());
    }
  }
  private user(actor: Actor) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    lazyRefreshProfile(this.sql, actor);
    return actor.userId;
  }
  private emit(event: WsServerEvent) {
    if (event.type === "inbox.updated" || event.type === "attention.updated") {
      const uid = String(event.owner_user_id ?? event.user_id);
      this.hub.sendToUsers([uid], event);
    } else if (typeof event.channel_id === "string") {
      this.hub.broadcastToChannel(this.sql, event.channel_id, event);
    } else {
      this.hub.sendToUsers(this.hub.connectedUserIds(), event);
    }
  }
  private presence() {
    if (!this.hasSchema) return;
    const online = this.hub.onlineUserIds();
    // Close callbacks can wake a hibernated DO after the socket has already closed.
    const last = this.ctx.storage.kv.get<string[]>("published_presence") ?? [];
    if (last.length === online.length && last.every((id, i) => id === online[i])) return;
    this.ctx.storage.kv.put("published_presence", online);
    this.emit({ type: "presence.updated", online_user_ids: online });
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
    await this.out.schedule();
    this.presence();
    return response;
  }
  override async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer) {
    this.hub.handleClientMessage(ws, message);
  }
  override async webSocketClose(ws: WebSocket, code: number, reason: string) {
    if (code === 1005 || code === 1006) ws.close();
    else ws.close(code, reason);
    this.presence();
  }
  override async webSocketError(ws: WebSocket) {
    ws.close(1011, "socket_error");
    this.presence();
  }
  private async write<T>(
    change: (events: WsServerEvent[]) => T,
    afterCommit?: () => void | Promise<void>,
  ) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    const events: WsServerEvent[] = [];
    const result = this.ctx.storage.transactionSync(() => {
      this.sql.exec(
        "UPDATE team_meta SET sync_epoch=sync_epoch+1,updated_at=? WHERE id=1",
        new Date().toISOString(),
      );
      return change(events);
    });
    await this.ctx.blockConcurrencyWhile(async () => {
      await this.out.schedule();
      await afterCommit?.();
      await this.out.flush();
      if (!this.hub.connectedUserIds().length) return;
      for (const event of events) this.emit(event);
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
        this.emit({ type: "request.updated", ...card });
        if (!inboxUpdates.has(card.request_id))
          this.emit({ type: "inbox.updated", owner_user_id, request_id: card.request_id });
      }
    });
    return result;
  }
  private addMember(actor: Actor, role: "owner" | "member", inviter: string | null) {
    this.sql.exec(
      "INSERT INTO team_members(user_id,display_name,avatar_url,role,invited_by_user_id) VALUES(?,?,?,?,?) ON CONFLICT(user_id) DO UPDATE SET status='active',role=excluded.role,display_name=excluded.display_name,avatar_url=excluded.avatar_url,invited_by_user_id=excluded.invited_by_user_id,left_at=NULL,joined_at=excluded.joined_at",
      actor.userId,
      actor.displayName,
      actor.avatarUrl,
      role,
      inviter,
    );
  }
  private joinGeneral(user: string) {
    const { id } = this.sql
      .exec<{ id: string }>("SELECT id FROM channels WHERE is_default=1")
      .one();
    this.sql.exec(
      "INSERT OR IGNORE INTO channel_members(channel_id,user_id) VALUES(?,?)",
      id,
      user,
    );
    this.out.team();
    this.out.membership(user);
    return id;
  }
  initialize(actor: Actor, id: string, name: string, slug: string) {
    if (!this.hasSchema) {
      migrate(this.ctx.storage);
      this.hasSchema = true;
    }
    return this.write(() => {
      this.sql.exec(
        "INSERT INTO team_meta(id,team_id,slug,name,owner_user_id,sync_epoch) VALUES(1,?,?,?,?,1)",
        id,
        slug,
        name,
        actor.userId,
      );
      this.addMember(actor, "owner", null);
      this.sql.exec(
        "INSERT INTO channels(id,slug,name,created_by,is_default) VALUES(?,'general','general',?,1)",
        v7(),
        actor.userId,
      );
      return { id, name, slug, channel_id: this.joinGeneral(actor.userId) };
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
    hash: string,
    hint: string,
    max: number | null,
    expires: string | null,
    label: string | null,
    allowPermanentInvites: boolean,
  ) {
    return this.write(() => {
      const user = this.user(actor);
      assertOwner(this.sql, user);
      governance.checkInviteExpiry(expires, allowPermanentInvites);
      const id = v7();
      this.sql.exec(
        "INSERT INTO team_invites(id,created_by,code_hash,code_hint,max_uses,expires_at,label) VALUES(?,?,?,?,?,?,?)",
        id,
        user,
        hash,
        hint,
        max,
        expires,
        label,
      );
      this.out.invite(hash);
      return { id, expires_at: expires, max_uses: max };
    });
  }
  private invite(hash: string) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    return (
      this.sql
        .exec<{
          created_by: string;
          revoked_at: string | null;
          expires_at: string | null;
          use_count: number;
          max_uses: number | null;
        }>(
          "SELECT created_by,revoked_at,expires_at,use_count,max_uses FROM team_invites WHERE code_hash=?",
          hash,
        )
        .toArray()[0] ?? fail("not_found")
    );
  }
  private inviteStatus(i: ReturnType<TeamDurableObject["invite"]>) {
    if (i.revoked_at) return "revoked";
    if (i.expires_at && Date.parse(i.expires_at) <= Date.now()) return "expired";
    if (i.max_uses !== null && i.use_count >= i.max_uses) return "exhausted";
    return "active";
  }
  private memberStatus(actor: Actor) {
    return this.sql
      .exec<{ status: "active" | "removed" | "left" }>(
        "SELECT status FROM team_members WHERE user_id=?",
        this.user(actor),
      )
      .toArray()[0]?.status;
  }
  preview(hash: string, maxMembers: number, actor?: Actor) {
    const invite = this.invite(hash);
    const details = this.sql
      .exec<{
        team_id: string;
        name: string;
        avatar_url: string | null;
        inviter: string;
        member_count: number;
      }>(
        "SELECT team_id,name,team_meta.avatar_url,coalesce(display_name,user_id) AS inviter,(SELECT count(*) FROM team_members WHERE status='active') AS member_count FROM team_meta,team_members WHERE user_id=?",
        invite.created_by,
      )
      .one();
    let status: string = this.inviteStatus(invite);
    const membership = actor && this.memberStatus(actor);
    if (status === "active" || status === "exhausted") {
      if (membership === "active") status = "already_member";
      if (membership === "removed") status = "removed";
    }
    if (status === "active" && details.member_count >= maxMembers) status = "team_full";
    return { ...details, already_member: membership === "active", status };
  }
  join(actor: Actor, hash: string, maxMembers: number) {
    return this.write((events) => {
      const i = this.invite(hash),
        status = this.inviteStatus(i);
      if (status === "expired" || status === "revoked") fail("invalid_invite");
      const { team_id } =
        this.sql
          .exec<{ team_id: string }>("SELECT team_id FROM team_meta WHERE status='active'")
          .toArray()[0] ?? fail("team_archived");
      const membership = this.memberStatus(actor);
      if (membership === "active") {
        const { id: channel_id } = this.sql
          .exec<{ id: string }>("SELECT id FROM channels WHERE is_default=1")
          .one();
        return { team_id, channel_id };
      }
      if (status !== "active") fail("invalid_invite");
      if (membership === "removed") fail("member_removed");
      const { count } = this.sql
        .exec<{ count: number }>("SELECT count(*) AS count FROM team_members WHERE status='active'")
        .one();
      if (count >= maxMembers) fail("team_full");
      events.push({ type: "member.joined", user_id: actor.userId });
      this.addMember(actor, "member", i.created_by);
      this.sql.exec("UPDATE team_invites SET use_count=use_count+1 WHERE code_hash=?", hash);
      return { team_id, channel_id: this.joinGeneral(actor.userId) };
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
    const user = this.user(actor);
    const member = assertActiveMember(this.sql, user);
    if (member.presence_preference !== preference) {
      this.sql.exec(
        "UPDATE team_members SET presence_preference=? WHERE user_id=?",
        preference,
        user,
      );
      this.presence();
      this.hub.sendToUsers([user], { type: "self.presence_updated", preference });
    }
    return { preference };
  }
  snapshot(actor: Actor, cid?: string) {
    return governance.buildSnapshot(this.sql, this.user(actor), cid, this.hub.onlineUserIds());
  }
  listInvites(actor: Actor) {
    return governance.listInvites(this.sql, this.user(actor));
  }
  listChannels(actor: Actor) {
    return channels.listChannels(this.sql, this.user(actor));
  }
  getMyDefaultBot(actor: Actor) {
    return bots.getMyDefaultBot(this.sql, this.user(actor));
  }
  messages(actor: Actor, cid: string, p: Paging) {
    return listMessages(this.sql, this.user(actor), cid, p);
  }
  reserveFile(actor: Actor, cid: string, input: FileInput, quota: number) {
    return this.write(() => files.reserve(this.sql, this.user(actor), cid, input, quota));
  }
  readFile(user: string, id: string) {
    if (!this.hasSchema || this.deletingTeamId) fail("not_found");
    return files.access(this.sql, user, id, "read");
  }
  authorizeUpload(user: string, id: string) {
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
      return await this.write(() => {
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
      });
    } catch (error) {
      // Cancellation or team deletion can finish while the request is streaming.
      await this.ctx.blockConcurrencyWhile(() => this.cleanKeys([key]));
      throw error;
    }
  }
  private async cleanKeys(keys: string[]) {
    await files.cleanUnusedKeys(this.hasSchema ? this.sql : null, this.env, keys);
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
    );
  }
  async uploadAvatar(actor: Actor, buffer: ArrayBuffer) {
    assertOwner(this.sql, this.user(actor));
    const format = avatarFormat(buffer);
    const { team_id } = this.sql.exec<{ team_id: string }>("SELECT team_id FROM team_meta").one();
    const key = avatarPrefix(team_id) + crypto.randomUUID() + "." + format.ext;
    return this.ctx.blockConcurrencyWhile(async () => {
      await this.env.PUBLIC_FILES.put(key, buffer, { httpMetadata: { contentType: format.type } });
      return this.updateTeam(actor, { avatar_url: this.env.PUBLIC_FILES_ORIGIN + "/" + key });
    });
  }
  updateTeam(actor: Actor, input: Parameters<typeof governance.updateTeamMeta>[2]) {
    let oldKey: string | undefined;
    return this.write(
      (events) => {
        if (input.avatar_url !== undefined) {
          const { team_id, avatar_url } = this.sql
            .exec<{ team_id: string; avatar_url: string | null }>(
              "SELECT team_id, avatar_url FROM team_meta",
            )
            .one();
          const origin = this.env.PUBLIC_FILES_ORIGIN;
          const previous = managedAvatarKey(origin, team_id, avatar_url);
          if (previous !== managedAvatarKey(origin, team_id, input.avatar_url)) oldKey = previous;
        }
        const result = governance.updateTeamMeta(this.out, this.user(actor), input);
        events.push({ type: "team.updated" });
        return result;
      },
      () => {
        if (oldKey) this.ctx.waitUntil(this.env.PUBLIC_FILES.delete(oldKey));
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
      () => this.hub.disconnectUser(actor.userId, 4003),
    );
  }
  removeMember(actor: Actor, uid: string) {
    return this.write(
      (events) => {
        const result = governance.removeMember(this.out, this.user(actor), uid);
        events.push({ type: "member.removed", user_id: uid });
        return result;
      },
      () => this.hub.disconnectUser(uid, 4003),
    );
  }
  archiveTeam(actor: Actor) {
    return this.write(
      () => governance.archiveTeam(this.out, this.user(actor)),
      () => this.hub.disconnectAll(4003),
    );
  }
  deleteTeam(actor: Actor) {
    const user = this.user(actor);
    const { owner_user_id } = this.sql
      .exec<{ owner_user_id: string }>("SELECT owner_user_id FROM team_meta")
      .one();
    if (owner_user_id !== user) fail("forbidden");
    return this.ctx.blockConcurrencyWhile(async () => {
      // Persist the retry alarm alongside the deletion marker before contacting D1.
      const alarm = this.ctx.storage.setAlarm(Date.now() + 2000);
      const { team_id } = this.sql
        .exec<{ team_id: string }>("UPDATE team_meta SET status='deleted' RETURNING team_id")
        .one();
      this.deletingTeamId = team_id;
      await alarm;
      await this.destroyTeam(team_id);
      return { disconnectAll: true };
    });
  }
  private async destroyTeam(teamId: string) {
    this.hub.disconnectAll(4003);
    let cursor: string | undefined;
    do {
      const page = await this.env.PUBLIC_FILES.list({ prefix: avatarPrefix(teamId), cursor });
      if (page.objects.length)
        await this.env.PUBLIC_FILES.delete(page.objects.map((object) => object.key));
      cursor = page.truncated ? page.cursor : undefined;
    } while (cursor);
    const prefix = `teams/${teamId}/files/`;
    await this.env.DB.prepare(
      "INSERT OR IGNORE INTO cowork_storage_cleanup_queue(id,team_id,target_kind,target_path) VALUES(?,?,'prefix',?)",
    )
      .bind(teamId, teamId, prefix)
      .run();
    // All directory projections reference teams with ON DELETE CASCADE.
    await this.env.DB.prepare("DELETE FROM teams WHERE id=?").bind(teamId).run();
    for (let i = 0; i < 2; i++) {
      const page = await this.env.COWORK_FILES.list({ prefix, limit: 1000 });
      if (page.objects.length)
        await this.env.COWORK_FILES.delete(page.objects.map((obj) => obj.key));
      if (!page.truncated) break;
      if (i === 1) return;
    }
    await this.env.DB.prepare("DELETE FROM cowork_storage_cleanup_queue WHERE id=?")
      .bind(teamId)
      .run();
    await this.ctx.storage.deleteAll();
    this.hasSchema = false;
    await this.ctx.storage.deleteAlarm();
  }
  revokeInvite(actor: Actor, iid: string) {
    return this.write(() => governance.revokeInvite(this.out, this.user(actor), iid));
  }
  resetInvite(
    actor: Actor,
    iid: string,
    hash: string,
    hint: string,
    allowPermanentInvites: boolean,
  ) {
    return this.write(() =>
      governance.resetInvite(this.out, this.user(actor), iid, hash, hint, allowPermanentInvites),
    );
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
  archiveChannel(actor: Actor, cid: string) {
    return this.write((events) => {
      const { channel, event } = channels.archiveChannel(this.out, this.user(actor), cid);
      if (event) events.push(event);
      return channel;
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
      events.push({ type: "attention.updated", user_id: actor.userId, channel_id: cid });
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
  updateBotStatus(actor: Actor, bid: string, status: BotWorkStatus) {
    return this.write((events) => {
      const { event, ...result } = bots.updateBotWorkStatus(
        this.sql,
        this.user(actor),
        bid,
        status,
      );
      if (event) events.push(event);
      return result;
    });
  }
  send(actor: Actor, cid: string, input: MessageInput) {
    return this.write((events) => {
      const { wsEvents, ...result } = sendMessage(this.out, this.user(actor), cid, input);
      events.push(...wsEvents);
      return result;
    });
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
      async () => {
        await this.cleanKeys(keys);
        await this.out.flushMessageRedactions(mid);
      },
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
  reserveReturnFiles(user: string, id: string, inputs: FileInput[], quota: number) {
    return this.write(() => reserveReturnFiles(this.sql, user, id, inputs, quota));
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
      return this.ctx.blockConcurrencyWhile(async () => {
        await this.ctx.storage.setAlarm(Date.now() + 60_000);
        await this.destroyTeam(deleting);
      });
    }
    let keys: string[] = [];
    await this.write(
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
  }
}
