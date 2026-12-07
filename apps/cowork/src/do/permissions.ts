import { fail, type Actor } from "../types";
import type { TeamRole, PresencePreference, ChannelKind } from "@pontia/cowork-contract/enums";

export function assertActiveMember(sql: SqlStorage, userId: string) {
  const member = sql
    .exec<{
      user_id: string;
      role: TeamRole;
      display_name: string | null;
      presence_preference: PresencePreference;
      team_status: string;
    }>(
      `SELECT user_id,role,display_name,presence_preference,t.status AS team_status FROM team_members m CROSS JOIN team_meta t
     WHERE m.user_id=? AND m.status='active'`,
      userId,
    )
    .toArray()[0];
  if (!member) fail("forbidden");
  if (member.team_status !== "active") fail("team_archived");
  return member;
}

export function assertOwner(sql: SqlStorage, userId: string) {
  const member = assertActiveMember(sql, userId);
  if (member.role !== "owner") fail("forbidden");
  return member;
}

// Queries using this predicate alias the channel as c and bind the active user ID.
export const readableChannel =
  "(c.kind<>'dm' OR EXISTS (SELECT 1 FROM channel_members WHERE channel_id=c.id AND user_id=?))";

export function assertChannelAccess(
  sql: SqlStorage,
  userId: string,
  channelId: string,
  opts: { allowArchived?: boolean } = {},
) {
  assertActiveMember(sql, userId);
  return memberChannelAccess(sql, userId, channelId, opts);
}

export function memberChannelAccess(
  sql: SqlStorage,
  userId: string,
  channelId: string,
  opts: { allowArchived?: boolean } = {},
) {
  const channel = sql
    .exec<{ id: string; kind: ChannelKind; created_by: string; archived_at: string | null }>(
      `SELECT id,kind,created_by,archived_at FROM channels c WHERE id=? AND ${readableChannel}`,
      channelId,
      userId,
    )
    .toArray()[0];
  if (!channel) fail("not_found");
  if (channel.archived_at && !opts.allowArchived) fail("channel_archived");
  return channel;
}

export function lazyRefreshProfile(sql: SqlStorage, actor: Actor) {
  sql.exec(
    `UPDATE team_members SET display_name=?,avatar_url=?,profile_updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
     WHERE user_id=? AND status='active' AND (display_name IS NOT ? OR avatar_url IS NOT ?)`,
    actor.displayName,
    actor.avatarUrl,
    actor.userId,
    actor.displayName,
    actor.avatarUrl,
  );
}
