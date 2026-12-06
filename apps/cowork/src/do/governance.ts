import { v7 } from "uuid";
import { fail } from "../types";
import { getMyDefaultBot, listTeamBots, unbindDeviceBots } from "./bots";
import { recentTopics } from "./topic-queries";
import { listChannels } from "./channels";
import type { Outbox } from "./outbox";
import { assertActiveMember, assertChannelAccess, assertOwner } from "./permissions";
import { closeDeliveredOwnerRequests, closePendingWhere } from "./request-closer";

type TeamMeta = {
  id: string;
  slug: string;
  name: string;
  description: string | null;
  avatar_url: string | null;
  owner_user_id: string;
  status: string;
  onboarding_dismissed_at: string | null;
};

const teamFields =
  "team_id AS id,slug,name,description,avatar_url,owner_user_id,status,onboarding_dismissed_at";

export function updateTeamMeta(
  out: Outbox,
  userId: string,
  input: { name?: string; description?: string; avatar_url?: string | null },
) {
  return out.transaction(() => {
    assertOwner(out.sql, userId);
    const team = out.sql
      .exec<TeamMeta>(
        `UPDATE team_meta SET name=coalesce(?,name),description=coalesce(?,description),
      avatar_url=CASE WHEN ? THEN ? ELSE avatar_url END,updated_at=? RETURNING ${teamFields}`,
        input.name ?? null,
        input.description ?? null,
        Number(input.avatar_url !== undefined),
        input.avatar_url ?? null,
        new Date().toISOString(),
      )
      .one();
    out.team();
    return team;
  });
}

export function dismissOnboarding(out: Outbox, userId: string) {
  assertActiveMember(out.sql, userId);
  return out.sql
    .exec(
      "UPDATE team_meta SET onboarding_dismissed_at=coalesce(onboarding_dismissed_at,?) RETURNING onboarding_dismissed_at",
      new Date().toISOString(),
    )
    .one();
}

export function assertOwnershipTransfer(sql: SqlStorage, ownerId: string, memberUserId: string) {
  assertOwner(sql, ownerId);
  if (assertActiveMember(sql, memberUserId).role !== "member") fail("invalid_state");
}

export function transferOwner(out: Outbox, ownerId: string, memberUserId: string) {
  return out.transaction(() => {
    assertOwnershipTransfer(out.sql, ownerId, memberUserId);
    out.sql.exec("UPDATE team_members SET role='member' WHERE user_id=?", ownerId);
    out.sql.exec("UPDATE team_members SET role='owner' WHERE user_id=?", memberUserId);
    out.sql.exec(
      "UPDATE team_meta SET owner_user_id=?,updated_at=?",
      memberUserId,
      new Date().toISOString(),
    );
    out.team();
    out.membership(ownerId);
    out.membership(memberUserId);
    return { owner_user_id: memberUserId };
  });
}

function endMembership(out: Outbox, target: string, status: "left" | "removed") {
  if (assertActiveMember(out.sql, target).role === "owner") fail("invalid_state");
  out.sql.exec(
    "UPDATE team_members SET status=?,left_at=? WHERE user_id=?",
    status,
    new Date().toISOString(),
    target,
  );
  out.sql.exec(
    `UPDATE channel_members SET unread_mention_count=0,
    last_read_seq=(SELECT last_message_seq FROM channels WHERE id=channel_members.channel_id)
    WHERE user_id=?`,
    target,
  );
  closeDeliveredOwnerRequests(out, target);
  closePendingWhere(out, "sender_user_id=?", [target], "sender_removed");
  const devices = out.sql
    .exec<{ device_id: string }>(
      "SELECT DISTINCT device_id FROM team_bots WHERE owner_user_id=? AND (is_team_member=1 OR is_default_for_owner=1)",
      target,
    )
    .toArray();
  for (const device of devices) unbindDeviceBots(out, device.device_id, target);
  out.team();
  out.membership(target);
  out.removeMemberProjections(target);
  return { kickUserId: target };
}

export function leaveTeam(out: Outbox, userId: string) {
  return out.transaction(() => endMembership(out, userId, "left"));
}

export function removeMember(out: Outbox, ownerId: string, targetUserId: string) {
  return out.transaction(() => {
    assertOwner(out.sql, ownerId);
    return endMembership(out, targetUserId, "removed");
  });
}

export function archiveTeam(out: Outbox, ownerId: string) {
  return out.transaction(() => {
    assertOwner(out.sql, ownerId);
    out.sql.exec("UPDATE team_meta SET status='archived',updated_at=?", new Date().toISOString());
    closePendingWhere(out, "1", [], "team_archived");
    out.team();
    return { disconnectAll: true };
  });
}

type Invite = {
  id: string;
  code_hint: string;
  label: string | null;
  max_uses: number | null;
  use_count: number;
  expires_at: string | null;
  revoked_at: string | null;
  created_at: string;
  created_by: string;
  revoked_by: string | null;
};

const inviteFields =
  "id,code_hint,label,max_uses,use_count,expires_at,revoked_at,created_at,created_by,revoked_by";

export function listInvites(sql: SqlStorage, ownerId: string) {
  assertOwner(sql, ownerId);
  return sql
    .exec<Invite>(`SELECT ${inviteFields} FROM team_invites ORDER BY created_at DESC,id DESC`)
    .toArray();
}

function revoke(out: Outbox, ownerId: string, inviteId: string) {
  assertOwner(out.sql, ownerId);
  const invite = out.sql
    .exec<{ code_hash: string }>(
      `UPDATE team_invites SET revoked_at=?,revoked_by=? WHERE id=? AND revoked_at IS NULL RETURNING code_hash`,
      new Date().toISOString(),
      ownerId,
      inviteId,
    )
    .toArray()
    .at(0);
  if (invite) out.invite(invite.code_hash);
  else if (!out.sql.exec("SELECT id FROM team_invites WHERE id=?", inviteId).toArray().length)
    fail("not_found");
  return Boolean(invite);
}

export function revokeInvite(out: Outbox, ownerId: string, inviteId: string) {
  return out.transaction(() => {
    revoke(out, ownerId, inviteId);
    return { id: inviteId };
  });
}

export function checkInviteExpiry(expiresAt: string | null, allowPermanentInvites: boolean) {
  if (allowPermanentInvites) return;
  if (expiresAt === null) fail("invite_expiry_required");
  if (Date.parse(expiresAt) > Date.now() + 7 * 24 * 60 * 60 * 1000)
    fail("invite_expiry_exceeds_seven_days");
}

export function resetInvite(
  out: Outbox,
  ownerId: string,
  inviteId: string,
  newHash: string,
  newHint: string,
  allowPermanentInvites: boolean,
) {
  return out.transaction(() => {
    if (!revoke(out, ownerId, inviteId)) fail("invalid_invite");
    const id = v7();
    const invite = out.sql
      .exec<Invite>(
        `INSERT INTO team_invites(id,created_by,code_hash,code_hint,label,max_uses,expires_at)
      SELECT ?,?,?,?,label,max_uses,expires_at FROM team_invites WHERE id=? RETURNING ${inviteFields}`,
        id,
        ownerId,
        newHash,
        newHint,
        inviteId,
      )
      .one();
    checkInviteExpiry(invite.expires_at, allowPermanentInvites);
    out.invite(newHash);
    return invite;
  });
}

export function buildSnapshot(
  sql: SqlStorage,
  userId: string,
  channelId: string | null | undefined,
  onlineUserIds: string[],
) {
  const { role, presence_preference } = assertActiveMember(sql, userId);
  if (channelId) assertChannelAccess(sql, userId, channelId);
  const channels = listChannels(sql, userId);
  const members = sql
    .exec<{
      user_id: string;
      display_name: string | null;
      avatar_url: string | null;
      role: string;
    }>(
      "SELECT user_id,display_name,avatar_url,role FROM team_members WHERE status='active' ORDER BY joined_at,user_id",
    )
    .toArray();
  const { sync_seq, ...meta } = sql
    .exec<TeamMeta & { sync_seq: number }>(
      `SELECT ${teamFields},sync_epoch AS sync_seq FROM team_meta`,
    )
    .one();
  const online = new Set(onlineUserIds);
  const active_requests = sql
    .exec(
      `SELECT id AS request_id,source_message_id,mention_kind,
    CASE WHEN mention_kind='team_bot' THEN original_team_bot_id END AS target_team_bot_id,
    CASE WHEN mention_kind='user' THEN owner_user_id END AS target_user_id,
    latest_message_version,status,is_self_trigger,rejection_reason,close_reason
    FROM inbox_requests WHERE channel_id=? AND status IN ('pending','delivered') ORDER BY created_at,id`,
      channelId ?? null,
    )
    .toArray();
  return {
    team: { ...meta, role, member_count: members.length },
    channels,
    recent_topics: recentTopics(sql),
    members,
    bots: listTeamBots(sql),
    my_presence_preference: presence_preference,
    online_user_ids: members.map((m) => m.user_id).filter((id) => online.has(id)),
    my_default_bot: getMyDefaultBot(sql, userId),
    sync_seq,
    active_requests,
  };
}
