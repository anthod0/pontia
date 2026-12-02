import { DurableObject } from "cloudflare:workers";
import { v7 } from "uuid";
import { fail, type Actor, type Env, type ReturnInput } from "../types";
import type { BotInput, Delivery, MessageInput, Paging, Receipt } from "../validation";
import { Outbox } from "./outbox";
import { migrate } from "./schema";
import { member, listMessages, sendMessage } from "./messages";
import { closeRequest, dismiss, publish, receipt, verify } from "./requests";

export class TeamDurableObject extends DurableObject<Env> {
  private out: Outbox;
  private sql: SqlStorage;
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    migrate(ctx.storage);
    this.sql = ctx.storage.sql;
    this.out = new Outbox(ctx.storage, env.DB);
  }
  private async write<T>(change: () => T) {
    const result = this.ctx.storage.transactionSync(() => {
      this.sql.exec(
        "UPDATE team_meta SET sync_epoch=sync_epoch+1,updated_at=? WHERE id=1",
        new Date().toISOString(),
      );
      return change();
    });
    await this.ctx.blockConcurrencyWhile(async () => {
      await this.out.schedule();
      await this.out.flush();
    });
    return result;
  }
  private addMember(actor: Actor, role: "owner" | "member", inviter: string | null) {
    this.sql.exec(
      "INSERT INTO team_members(user_id,display_name,avatar_url,role,invited_by_user_id) VALUES(?,?,?,?,?)",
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
    this.sql.exec("INSERT INTO channel_members(channel_id,user_id) VALUES(?,?)", id, user);
    this.out.team();
    this.out.membership(user);
    return id;
  }
  initialize(actor: Actor, id: string, name: string, slug: string) {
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
    return (
      this.sql
        .exec<{ id: string; name: string; slug: string; channel_id: string }>(
          "SELECT t.team_id AS id,t.name,t.slug,c.id AS channel_id FROM team_meta t,channels c WHERE c.is_default=1",
        )
        .toArray()[0] ?? null
    );
  }
  createInvite(
    user: string,
    hash: string,
    hint: string,
    max: number | null,
    expires: string | null,
  ) {
    return this.write(() => {
      if (member(this.sql, user).role !== "owner") fail("forbidden");
      const id = v7();
      this.sql.exec(
        "INSERT INTO team_invites(id,created_by,code_hash,code_hint,max_uses,expires_at) VALUES(?,?,?,?,?,?)",
        id,
        user,
        hash,
        hint,
        max,
        expires,
      );
      this.out.invite(hash);
      return { id, expires_at: expires, max_uses: max };
    });
  }
  private invite(hash: string) {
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
  preview(hash: string) {
    const invite = this.invite(hash);
    const details = this.sql
      .exec<{ name: string; inviter: string; member_count: number }>(
        "SELECT name,coalesce(display_name,user_id) AS inviter,(SELECT count(*) FROM team_members WHERE status='active') AS member_count FROM team_meta,team_members WHERE user_id=?",
        invite.created_by,
      )
      .one();
    return { ...details, status: this.inviteStatus(invite) };
  }
  join(actor: Actor, hash: string) {
    return this.write(() => {
      const i = this.invite(hash),
        status = this.inviteStatus(i);
      if (status === "expired" || status === "revoked") fail("invalid_invite");
      const { team_id } = this.sql.exec<{ team_id: string }>("SELECT team_id FROM team_meta").one();
      const existing = this.sql
        .exec<{ channel_id: string }>(
          "SELECT channel_id FROM channel_members JOIN channels ON channels.id=channel_id WHERE user_id=? AND is_default=1",
          actor.userId,
        )
        .toArray()[0];
      if (existing) return { team_id, ...existing };
      if (status !== "active") fail("invalid_invite");
      this.addMember(actor, "member", i.created_by);
      this.sql.exec("UPDATE team_invites SET use_count=use_count+1 WHERE code_hash=?", hash);
      return { team_id, channel_id: this.joinGeneral(actor.userId) };
    });
  }
  members(user: string) {
    member(this.sql, user);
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
      bots: this.sql
        .exec<{ id: string; name: string; owner_user_id: string }>(
          "SELECT id,name,owner_user_id FROM team_bots WHERE is_team_member=1 ORDER BY name,id",
        )
        .toArray(),
    };
  }
  addBot(user: string, input: BotInput) {
    return this.write(() => {
      member(this.sql, user);
      const { id } = this.sql
        .exec<{ id: string }>(
          `INSERT INTO team_bots(id,owner_user_id,device_id,local_bot_id,name) VALUES(?,?,?,?,?)
     ON CONFLICT(device_id,local_bot_id) DO UPDATE SET is_team_member=1,name=excluded.name,updated_at=excluded.updated_at WHERE owner_user_id=excluded.owner_user_id RETURNING id`,
          v7(),
          user,
          input.device_id,
          input.local_bot_id,
          input.name,
        )
        .one();
      this.out.bot(id);
      return { id, name: input.name, owner_user_id: user };
    });
  }
  removeBot(user: string, id: string) {
    return this.write(() => {
      member(this.sql, user);
      const bot =
        this.sql
          .exec<{ owner_user_id: string }>("SELECT owner_user_id FROM team_bots WHERE id=?", id)
          .toArray()[0] ?? fail("not_found");
      if (bot.owner_user_id !== user) fail("forbidden");
      this.sql.exec(
        "UPDATE team_bots SET is_team_member=0,updated_at=? WHERE id=?",
        new Date().toISOString(),
        id,
      );
      for (const r of this.sql
        .exec<{ id: string }>(
          "SELECT id FROM inbox_requests WHERE target_team_bot_id=? AND status='pending'",
          id,
        )
        .toArray())
        closeRequest(this.out, r.id, "bot_unbound");
      this.out.bot(id, true);
      return { id };
    });
  }
  send(user: string, cid: string, input: MessageInput) {
    return this.write(() => sendMessage(this.out, user, cid, input));
  }
  messages(user: string, cid: string, p: Paging) {
    return listMessages(this.sql, user, cid, p);
  }
  verifyDelivery(user: string, id: string, input: Delivery) {
    return this.write(() => verify(this.out, user, id, input));
  }
  recordReceipt(user: string, id: string, input: Receipt) {
    return this.write(() => receipt(this.out, user, id, input));
  }
  dismiss(user: string, id: string, reason: string | null) {
    return this.write(() => dismiss(this.out, user, id, reason));
  }
  publishReturn(input: ReturnInput) {
    return this.write(() => publish(this.out, input));
  }
  override async alarm() {
    await this.write(() => {
      for (const r of this.sql
        .exec<{ id: string }>(
          "SELECT id FROM inbox_requests WHERE status='pending' AND expires_at<=? LIMIT 50",
          new Date().toISOString(),
        )
        .toArray())
        closeRequest(this.out, r.id, "timeout");
    });
  }
}
