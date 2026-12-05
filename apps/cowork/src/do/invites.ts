import type { TeamRole } from "@pontia/cowork-contract/enums";
import { v7 } from "uuid";
import { fail, type Actor } from "../types";
import type { WsServerEvent } from "@pontia/cowork-contract/ws";
import { assertOwner } from "./permissions";
import * as governance from "./governance";
import type { Outbox } from "./outbox";
export function addMember(sql: SqlStorage, actor: Actor, role: TeamRole, inviter: string | null) {
  sql.exec(
    "INSERT INTO team_members(user_id,display_name,avatar_url,role,invited_by_user_id) VALUES(?,?,?,?,?) ON CONFLICT(user_id) DO UPDATE SET status='active',role=excluded.role,display_name=excluded.display_name,avatar_url=excluded.avatar_url,invited_by_user_id=excluded.invited_by_user_id,left_at=NULL,joined_at=excluded.joined_at",
    actor.userId,
    actor.displayName,
    actor.avatarUrl,
    role,
    inviter,
  );
}
export function joinGeneral(out: Outbox, user: string) {
  const sql = out.sql;
  const { id } = sql.exec<{ id: string }>("SELECT id FROM channels WHERE is_default=1").one();
  sql.exec("INSERT OR IGNORE INTO channel_members(channel_id,user_id) VALUES(?,?)", id, user);
  out.team();
  out.membership(user);
  return id;
}
export function createInvite(
  out: Outbox,
  user: string,
  hash: string,
  hint: string,
  max: number | null,
  expires: string | null,
  label: string | null,
  allowPermanentInvites: boolean,
) {
  const sql = out.sql;
  assertOwner(sql, user);
  governance.checkInviteExpiry(expires, allowPermanentInvites);
  const id = v7();
  sql.exec(
    "INSERT INTO team_invites(id,created_by,code_hash,code_hint,max_uses,expires_at,label) VALUES(?,?,?,?,?,?,?)",
    id,
    user,
    hash,
    hint,
    max,
    expires,
    label,
  );
  out.invite(hash);
  return { id, expires_at: expires, max_uses: max };
}
function invite(sql: SqlStorage, hash: string) {
  return (
    sql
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
function inviteStatus(i: ReturnType<typeof invite>) {
  if (i.revoked_at) return "revoked";
  if (i.expires_at && Date.parse(i.expires_at) <= Date.now()) return "expired";
  if (i.max_uses !== null && i.use_count >= i.max_uses) return "exhausted";
  return "active";
}
function memberStatus(sql: SqlStorage, user: string) {
  return sql
    .exec<{ status: "active" | "removed" | "left" }>(
      "SELECT status FROM team_members WHERE user_id=?",
      user,
    )
    .toArray()[0]?.status;
}
export function preview(sql: SqlStorage, hash: string, maxMembers: number, user?: string) {
  const invitation = invite(sql, hash);
  const details = sql
    .exec<{
      team_id: string;
      name: string;
      avatar_url: string | null;
      inviter: string;
      member_count: number;
    }>(
      "SELECT team_id,name,team_meta.avatar_url,coalesce(display_name,user_id) AS inviter,(SELECT count(*) FROM team_members WHERE status='active') AS member_count FROM team_meta,team_members WHERE user_id=?",
      invitation.created_by,
    )
    .one();
  let status: string = inviteStatus(invitation);
  const membership = user && memberStatus(sql, user);
  if (status === "active" || status === "exhausted") {
    if (membership === "active") status = "already_member";
    if (membership === "removed") status = "removed";
  }
  if (status === "active" && details.member_count >= maxMembers) status = "team_full";
  return { ...details, already_member: membership === "active", status };
}
export function join(
  out: Outbox,
  actor: Actor,
  hash: string,
  maxMembers: number,
  events: WsServerEvent[],
) {
  const sql = out.sql;
  const i = invite(sql, hash),
    status = inviteStatus(i);
  if (status === "expired" || status === "revoked") fail("invalid_invite");
  const { team_id } =
    sql
      .exec<{ team_id: string }>("SELECT team_id FROM team_meta WHERE status='active'")
      .toArray()[0] ?? fail("team_archived");
  const membership = memberStatus(sql, actor.userId);
  if (membership === "active") {
    const { id: channel_id } = sql
      .exec<{ id: string }>("SELECT id FROM channels WHERE is_default=1")
      .one();
    return { team_id, channel_id };
  }
  if (status !== "active") fail("invalid_invite");
  if (membership === "removed") fail("member_removed");
  const { count } = sql
    .exec<{ count: number }>("SELECT count(*) AS count FROM team_members WHERE status='active'")
    .one();
  if (count >= maxMembers) fail("team_full");
  events.push({ type: "member.joined", user_id: actor.userId });
  addMember(sql, actor, "member", i.created_by);
  sql.exec("UPDATE team_invites SET use_count=use_count+1 WHERE code_hash=?", hash);
  return { team_id, channel_id: joinGeneral(out, actor.userId) };
}
