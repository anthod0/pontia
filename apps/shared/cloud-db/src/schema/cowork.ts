import { sql } from "drizzle-orm";
import {
  check,
  index,
  integer,
  primaryKey,
  sqliteTable,
  text,
  uniqueIndex,
} from "drizzle-orm/sqlite-core";

import { timestamp } from "./timestamp";
import { devices, users } from "./cloud";

export const teams = sqliteTable(
  "teams",
  {
    id: text().notNull(),
    ownerUserId: text("owner_user_id")
      .notNull()
      .references(() => users.id, { onDelete: "restrict" }),
    slug: text().notNull(),
    name: text().notNull(),
    description: text(),
    avatarUrl: text("avatar_url"),
    doObjectId: text("do_object_id").notNull(),
    memberCount: integer("member_count").notNull().default(0),
    maxMembers: integer("max_members"),
    storageQuotaBytes: integer("storage_quota_bytes"),
    allowPermanentInvites: integer("allow_permanent_invites").notNull().default(0),
    status: text({ enum: ["active", "archived", "deleted"] }).notNull(),
    syncSeq: integer("sync_seq").notNull(),
    createdAt: text("created_at").notNull().default(timestamp),
    updatedAt: text("updated_at").notNull().default(timestamp),
  },
  (t) => [
    primaryKey({ columns: [t.id] }),
    uniqueIndex("idx_teams_slug").on(t.slug),
    uniqueIndex("idx_teams_do_object_id").on(t.doObjectId),
    index("idx_teams_owner_user_id").on(t.ownerUserId),
    check(
      "teams_slug_check",
      sql`length(${t.slug}) BETWEEN 3 AND 48 AND ${t.slug} NOT GLOB '*[^a-z0-9-]*'`,
    ),
    check("teams_status_check", sql`${t.status} IN ('active', 'archived', 'deleted')`),
    check("teams_member_count_check", sql`${t.memberCount} >= 0`),
  ],
);

export const teamMemberships = sqliteTable(
  "team_memberships",
  {
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    teamId: text("team_id")
      .notNull()
      .references(() => teams.id, { onDelete: "cascade" }),
    role: text({ enum: ["owner", "member"] }).notNull(),
    status: text({ enum: ["active", "left", "removed"] }).notNull(),
    lastChannelId: text("last_channel_id"),
    lastVisitedAt: text("last_visited_at"),
    pendingInboxCount: integer("pending_inbox_count").notNull().default(0),
    inProgressInboxCount: integer("in_progress_inbox_count").notNull().default(0),
    completedInboxCount: integer("completed_inbox_count").notNull().default(0),
    unreadAttentionCount: integer("unread_attention_count").notNull().default(0),
    syncSeq: integer("sync_seq").notNull(),
    joinedAt: text("joined_at").notNull().default(timestamp),
    createdAt: text("created_at").notNull().default(timestamp),
    updatedAt: text("updated_at").notNull().default(timestamp),
  },
  (t) => [
    primaryKey({ columns: [t.userId, t.teamId] }),
    check("team_memberships_role_check", sql`${t.role} IN ('owner', 'member')`),
    check("team_memberships_status_check", sql`${t.status} IN ('active', 'left', 'removed')`),
    check("team_memberships_pending_inbox_count_check", sql`${t.pendingInboxCount} >= 0`),
    check("team_memberships_in_progress_inbox_count_check", sql`${t.inProgressInboxCount} >= 0`),
    check("team_memberships_completed_inbox_count_check", sql`${t.completedInboxCount} >= 0`),
    check("team_memberships_unread_attention_count_check", sql`${t.unreadAttentionCount} >= 0`),
    index("idx_team_memberships_user_active")
      .on(t.userId, sql`${t.lastVisitedAt} DESC`, sql`${t.joinedAt} DESC`)
      .where(sql`${t.status} = 'active'`),
    index("idx_team_memberships_team_active")
      .on(t.teamId)
      .where(sql`${t.status} = 'active'`),
  ],
);

export const teamInviteRoutes = sqliteTable(
  "team_invite_routes",
  {
    codeHash: text("code_hash").notNull(),
    teamId: text("team_id")
      .notNull()
      .references(() => teams.id, { onDelete: "cascade" }),
    inviteId: text("invite_id").notNull(),
    expiresAt: text("expires_at"),
    revokedAt: text("revoked_at"),
    createdAt: text("created_at").notNull().default(timestamp),
    updatedAt: text("updated_at").notNull().default(timestamp),
  },
  (t) => [
    primaryKey({ columns: [t.codeHash] }),
    uniqueIndex("idx_team_invite_routes_team_invite").on(t.teamId, t.inviteId),
    index("idx_team_invite_routes_expires_at")
      .on(t.expiresAt)
      .where(sql`${t.expiresAt} IS NOT NULL`),
  ],
);

export const teamBotBindings = sqliteTable(
  "team_bot_bindings",
  {
    teamId: text("team_id")
      .notNull()
      .references(() => teams.id, { onDelete: "cascade" }),
    teamBotId: text("team_bot_id").notNull(),
    ownerUserId: text("owner_user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    deviceId: text("device_id")
      .notNull()
      .references(() => devices.id, { onDelete: "cascade" }),
    localBotId: text("local_bot_id").notNull(),
    botName: text("bot_name").notNull(),
    createdAt: text("created_at").notNull().default(timestamp),
    updatedAt: text("updated_at").notNull().default(timestamp),
  },
  (t) => [
    primaryKey({ columns: [t.teamId, t.teamBotId] }),
    uniqueIndex("idx_team_bot_bindings_team_device_bot").on(t.teamId, t.deviceId, t.localBotId),
    index("idx_team_bot_bindings_owner_device_bot").on(t.ownerUserId, t.deviceId, t.localBotId),
    index("idx_team_bot_bindings_device").on(t.deviceId),
  ],
);

export const coworkInboxIndex = sqliteTable(
  "cowork_inbox_index",
  {
    requestId: text("request_id").notNull(),
    ownerUserId: text("owner_user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    teamId: text("team_id")
      .notNull()
      .references(() => teams.id, { onDelete: "cascade" }),
    status: text({ enum: ["pending", "delivered", "returned", "dismissed"] }).notNull(),
    rejectionReason: text("rejection_reason"),
    closeReason: text("close_reason"),
    channelId: text("channel_id").notNull(),
    channelName: text("channel_name").notNull(),
    sourceMessageId: text("source_message_id").notNull(),
    senderUserId: text("sender_user_id").notNull(),
    senderDisplayName: text("sender_display_name").notNull(),
    senderRole: text("sender_role").notNull(),
    mentionKind: text("mention_kind", { enum: ["user", "team_bot"] })
      .notNull()
      .default("team_bot"),
    targetTeamBotId: text("target_team_bot_id").notNull(),
    targetDeviceId: text("target_device_id").notNull(),
    targetLocalBotId: text("target_local_bot_id").notNull(),
    targetBotName: text("target_bot_name").notNull(),
    attachmentCount: integer("attachment_count").notNull().default(0),
    attachmentsJson: text("attachments_json").notNull().default("[]"),
    snapshotBody: text("snapshot_body").notNull(),
    latestBody: text("latest_body").notNull(),
    latestMessageVersion: integer("latest_message_version").notNull(),
    deliveredPromptText: text("delivered_prompt_text"),
    isSelfTrigger: integer("is_self_trigger").notNull(),
    sourceEdited: integer("source_edited").notNull(),
    localBotMessageId: text("local_bot_message_id"),
    expiresAt: text("expires_at").notNull(),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    syncSeq: integer("sync_seq").notNull(),
  },
  (t) => [
    primaryKey({ columns: [t.requestId] }),
    check("cowork_inbox_attachments_json_check", sql`json_valid(${t.attachmentsJson})`),
    check(
      "cowork_inbox_status_check",
      sql`${t.status} IN ('pending', 'delivered', 'returned', 'dismissed')`,
    ),
    index("idx_cowork_inbox_team_message").on(t.teamId, t.sourceMessageId),
    index("idx_cowork_inbox_owner_status").on(
      t.ownerUserId,
      t.status,
      sql`${t.createdAt} DESC`,
      t.requestId,
    ),
    index("idx_cowork_inbox_owner_team").on(
      t.ownerUserId,
      t.teamId,
      t.status,
      sql`${t.createdAt} DESC`,
    ),
    index("idx_cowork_inbox_owner_device").on(
      t.ownerUserId,
      t.targetDeviceId,
      t.status,
      t.createdAt,
    ),
    index("idx_cowork_inbox_local_message")
      .on(t.ownerUserId, t.localBotMessageId)
      .where(sql`${t.localBotMessageId} IS NOT NULL`),
  ],
);

export const coworkAttentionIndex = sqliteTable(
  "cowork_attention_index",
  {
    id: text().notNull(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    teamId: text("team_id")
      .notNull()
      .references(() => teams.id, { onDelete: "cascade" }),
    channelId: text("channel_id").notNull(),
    channelName: text("channel_name").notNull(),
    attentionKind: text("attention_kind", { enum: ["mention", "dm"] }).notNull(),
    messageId: text("message_id").notNull(),
    messageSeq: integer("message_seq").notNull(),
    actorUserId: text("actor_user_id").notNull(),
    actorDisplayName: text("actor_display_name").notNull(),
    previewText: text("preview_text").notNull(),
    unreadCount: integer("unread_count").notNull().default(1),
    syncSeq: integer("sync_seq").notNull(),
    createdAt: text("created_at").notNull().default(timestamp),
    updatedAt: text("updated_at").notNull().default(timestamp),
  },
  (t) => [
    primaryKey({ columns: [t.id] }),
    check("cowork_attention_kind_check", sql`${t.attentionKind} IN ('mention', 'dm')`),
    check("cowork_attention_unread_count_check", sql`${t.unreadCount} >= 1`),
    index("idx_cowork_attention_team_message").on(t.teamId, t.messageId),
    index("idx_cowork_attention_user_created").on(t.userId, sql`${t.createdAt} DESC`, t.id),
    index("idx_cowork_attention_user_channel").on(t.userId, t.teamId, t.channelId, t.messageSeq),
  ],
);

export const coworkStorageCleanupQueue = sqliteTable(
  "cowork_storage_cleanup_queue",
  {
    id: text().primaryKey(),
    teamId: text("team_id").notNull(),
    targetKind: text("target_kind", { enum: ["key", "prefix"] }).notNull(),
    targetPath: text("target_path").notNull(),
    attempts: integer().notNull().default(0),
    nextRetryAt: text("next_retry_at").notNull().default(timestamp),
    lastError: text("last_error"),
    createdAt: text("created_at").notNull().default(timestamp),
  },
  (t) => [
    check("cowork_storage_cleanup_kind_check", sql`${t.targetKind} IN ('key', 'prefix')`),
    index("idx_cowork_storage_cleanup_retry").on(t.nextRetryAt),
  ],
);

export const coworkDeviceUnbindQueue = sqliteTable(
  "cowork_device_unbind_queue",
  {
    deviceId: text("device_id").notNull(),
    userId: text("user_id").notNull(),
  },
  (t) => [primaryKey({ columns: [t.deviceId, t.userId] })],
);
