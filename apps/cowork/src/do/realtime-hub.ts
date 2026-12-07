import {
  WS_MEMBERSHIP_REVOKED,
  WS_SESSION_EXPIRED,
  type WsServerEvent,
} from "@pontia/cowork-contract/ws";
import type { PresencePreference } from "@pontia/cowork-contract/enums";
import type { Actor } from "../types";
import { assertActiveMember } from "./permissions";

export class RealtimeHub {
  constructor(private readonly ctx: DurableObjectState) {}

  acceptMemberSocket(actor: Actor) {
    const member = assertActiveMember(this.ctx.storage.sql, actor.userId);
    const { 0: client, 1: server } = new WebSocketPair();
    this.ctx.acceptWebSocket(server, ["user:" + actor.userId]);
    server.serializeAttachment({ ...actor, expiresAt: Date.now() + 60 * 60_000 });
    const { sync_seq } = this.ctx.storage.sql
      .exec<{ sync_seq: number }>("SELECT sync_epoch AS sync_seq FROM team_meta")
      .one();
    server.send(
      JSON.stringify({
        type: "session.ready",
        sync_seq,
        online_user_ids: this.onlineUserIds(),
        preference: member.presence_preference,
      } satisfies WsServerEvent),
    );
    return new Response(null, { status: 101, webSocket: client });
  }

  restorePresence() {
    this.closeExpired();
    if (this.ctx.getWebSockets().length && !this.ctx.storage.kv.get("published_presence"))
      this.ctx.storage.kv.put("published_presence", this.onlineUserIds());
  }

  publishPresence() {
    const online = this.onlineUserIds();
    // Close callbacks can wake a hibernated DO after the socket has already closed.
    const last = this.ctx.storage.kv.get<string[]>("published_presence") ?? [];
    if (last.length === online.length && last.every((id, i) => id === online[i])) return;
    this.ctx.storage.kv.put("published_presence", online);
    this.sendToUsers(this.connectedUserIds(), {
      type: "presence.updated",
      online_user_ids: online,
    });
  }
  setPresence(user: string, preference: PresencePreference) {
    const sql = this.ctx.storage.sql;
    const member = assertActiveMember(sql, user);
    if (member.presence_preference !== preference) {
      sql.exec("UPDATE team_members SET presence_preference=? WHERE user_id=?", preference, user);
      this.publishPresence();
      this.sendToUsers([user], { type: "self.presence_updated", preference });
    }
    return { preference };
  }
  nextExpiry() {
    let next = Infinity;
    for (const ws of this.ctx.getWebSockets()) {
      if (ws.readyState === WebSocket.OPEN)
        next = Math.min(next, ws.deserializeAttachment().expiresAt ?? 0);
    }
    return next;
  }

  closeExpired() {
    for (const ws of this.ctx.getWebSockets()) {
      if (
        ws.readyState === WebSocket.OPEN &&
        (ws.deserializeAttachment().expiresAt ?? 0) <= Date.now()
      )
        ws.close(WS_SESSION_EXPIRED, "session_expired");
    }
  }

  broadcastToChannel(sql: SqlStorage, channelId: string, event: WsServerEvent) {
    const users = sql.exec<{ user_id: string }>(
      `SELECT m.user_id FROM team_members m, channels c, team_meta t
       WHERE c.id=? AND t.status='active' AND m.status='active' AND
         (c.kind<>'dm' OR EXISTS (SELECT 1 FROM channel_members WHERE channel_id=c.id AND user_id=m.user_id))`,
      channelId,
    );
    const parent = sql
      .exec<{ parent_channel_id: string; parent_message_id: string | null }>(
        "SELECT parent_channel_id,parent_message_id FROM channels WHERE id=? AND kind='topic'",
        channelId,
      )
      .toArray()[0];
    this.sendToUsers(
      Array.from(users, (row) => row.user_id),
      parent ? { ...event, ...parent } : event,
    );
  }

  sendToUsers(userIds: Iterable<string>, event: WsServerEvent) {
    const frame = JSON.stringify(event);
    for (const userId of new Set(userIds)) {
      for (const ws of this.ctx.getWebSockets("user:" + userId)) {
        if (ws.readyState === WebSocket.OPEN) ws.send(frame);
      }
    }
  }

  disconnectUser(userId: string, code = WS_MEMBERSHIP_REVOKED, reason = "membership_revoked") {
    for (const ws of this.ctx.getWebSockets("user:" + userId)) ws.close(code, reason);
  }

  disconnectAll(code = WS_MEMBERSHIP_REVOKED, reason = "team_closed") {
    for (const ws of this.ctx.getWebSockets()) ws.close(code, reason);
  }

  handleClientMessage(ws: WebSocket, raw: string | ArrayBuffer) {
    if (typeof raw !== "string") return;
    let frame;
    try {
      frame = JSON.parse(raw);
    } catch {
      return;
    }
    if (frame?.type === "ping") ws.send(JSON.stringify({ type: "pong", ts: Date.now() }));
  }

  connectedUserIds() {
    const connected = new Set<string>();
    for (const ws of this.ctx.getWebSockets()) {
      if (ws.readyState === WebSocket.OPEN)
        connected.add((ws.deserializeAttachment() as Actor).userId);
    }
    return [...connected];
  }

  onlineUserIds() {
    const connected = this.connectedUserIds();
    if (!connected.length) return [];
    return this.ctx.storage.sql
      .exec<{ user_id: string }>(
        `SELECT user_id FROM team_members WHERE status='active' AND presence_preference='online'
       AND user_id IN (SELECT value FROM json_each(?)) ORDER BY user_id`,
        JSON.stringify(connected),
      )
      .toArray()
      .map((row) => row.user_id);
  }
}
