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

const timestamp = sql`(strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))`;

export const users = sqliteTable(
  "users",
  {
    id: text().notNull(),
    displayName: text("display_name"),
    avatarUrl: text("avatar_url"),
    createdAt: text("created_at").notNull().default(timestamp),
  },
  (table) => [primaryKey({ columns: [table.id] })],
);

export const edges = sqliteTable(
  "edges",
  {
    id: text().notNull(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "restrict" }),
    accessScope: text("access_scope", { enum: ["private", "public"] })
      .notNull()
      .default("private"),
    name: text().notNull(),
    tunnelUrl: text("tunnel_url").notNull(),
    serviceCredentialHash: text("service_credential_hash").notNull(),
    createdAt: text("created_at").notNull().default(timestamp),
    updatedAt: text("updated_at").notNull().default(timestamp),
    previewLabel: text("preview_label"),
    previewEnabled: integer("preview_enabled").notNull().default(0),
  },
  (table) => [
    primaryKey({ columns: [table.id] }),
    index("idx_edges_user_id").on(table.userId),
    index("idx_edges_access_scope").on(table.accessScope),
    uniqueIndex("idx_edges_preview_label").on(table.previewLabel),
    uniqueIndex("idx_edges_tunnel_url").on(table.tunnelUrl),
    check("edges_preview_enabled_check", sql`${table.previewEnabled} IN (0, 1)`),
    check("edges_access_scope_check", sql`${table.accessScope} IN ('private', 'public')`),
  ],
);

export const devices = sqliteTable(
  "devices",
  {
    id: text().notNull(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    edgeId: text("edge_id")
      .notNull()
      .references(() => edges.id, { onDelete: "restrict" }),
    edgeMode: text("edge_mode", { enum: ["auto", "fixed"] })
      .notNull()
      .default("auto"),
    handle: text().notNull(),
    name: text().notNull(),
    e2ePublicKey: text("e2e_public_key"),
    e2eKeyVersion: integer("e2e_key_version"),
    lastHeartbeatAt: text("last_heartbeat_at"),
    createdAt: text("created_at").notNull().default(timestamp),
    updatedAt: text("updated_at").notNull().default(timestamp),
  },
  (table) => [
    primaryKey({ columns: [table.id] }),
    index("idx_devices_user_id").on(table.userId),
    index("idx_devices_edge_id").on(table.edgeId),
    uniqueIndex("idx_devices_user_handle").on(table.userId, table.handle),
    uniqueIndex("idx_devices_e2e_public_key").on(table.e2ePublicKey),
    index("idx_devices_e2e_key_version").on(table.e2eKeyVersion),
    check(
      "devices_handle_format_check",
      sql`length(${table.handle}) BETWEEN 4 AND 48 AND substr(${table.handle}, 1, 1) GLOB '[a-z]' AND ${table.handle} NOT GLOB '*[^a-z0-9_-]*'`,
    ),
  ],
);

export const edgeTickets = sqliteTable(
  "edge_tickets",
  {
    id: integer().notNull().primaryKey(),
    purpose: text({
      enum: ["edge_deployment", "device_tunnel", "browser_admission"],
    }).notNull(),
    secretHash: text("secret_hash").notNull(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    expectedEdgeId: text("expected_edge_id").notNull(),
    payload: text().notNull(),
    expiresAt: text("expires_at").notNull(),
    consumedAt: text("consumed_at"),
    createdAt: text("created_at").notNull().default(timestamp),
  },
  (table) => [
    check(
      "edge_tickets_purpose_check",
      sql`${table.purpose} IN ('edge_deployment', 'device_tunnel', 'browser_admission')`,
    ),
    check("edge_tickets_payload_json_check", sql`json_valid(${table.payload})`),
    uniqueIndex("idx_edge_tickets_secret_hash").on(table.secretHash),
    index("idx_edge_tickets_expires_at").on(table.expiresAt),
  ],
);

export const accounts = sqliteTable(
  "accounts",
  {
    id: text().notNull(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    provider: text({ enum: ["google", "github"] }).notNull(),
    providerSubject: text("provider_subject").notNull(),
    email: text(),
    emailVerified: integer("email_verified", { mode: "boolean" })
      .notNull()
      .default(sql`0`),
    createdAt: text("created_at").notNull().default(timestamp),
    updatedAt: text("updated_at").notNull().default(timestamp),
  },
  (table) => [
    primaryKey({ columns: [table.id] }),
    check("accounts_provider_check", sql`${table.provider} IN ('google', 'github')`),
    uniqueIndex("idx_accounts_provider_subject").on(table.provider, table.providerSubject),
    uniqueIndex("idx_accounts_user_provider").on(table.userId, table.provider),
  ],
);

export const authSessions = sqliteTable(
  "auth_sessions",
  {
    id: text().notNull(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    accountId: text("account_id").references(() => accounts.id, {
      onDelete: "set null",
    }),
    kind: text({ enum: ["browser", "cli"] })
      .notNull()
      .default("browser"),
    tokenHash: text("token_hash"),
    expiresAt: text("expires_at"),
    ip: text(),
    userAgent: text("user_agent"),
    country: text(),
    lastSeenAt: text("last_seen_at"),
    createdAt: text("created_at").notNull().default(timestamp),
  },
  (table) => [
    primaryKey({ columns: [table.id] }),
    index("idx_auth_sessions_user_id").on(table.userId),
    uniqueIndex("idx_auth_sessions_token_hash").on(table.tokenHash),
  ],
);

export const deviceAuthorizations = sqliteTable(
  "device_authorizations",
  {
    id: text().notNull(),
    deviceCodeHash: text("device_code_hash").notNull(),
    userCode: text("user_code").notNull(),
    status: text({
      enum: ["pending", "approved", "denied", "consumed"],
    }).notNull(),
    userId: text("user_id").references(() => users.id, {
      onDelete: "cascade",
    }),
    expiresAt: text("expires_at").notNull(),
    lastPolledAt: text("last_polled_at"),
    createdAt: text("created_at").notNull().default(timestamp),
  },
  (table) => [
    primaryKey({ columns: [table.id] }),
    uniqueIndex("idx_device_authorizations_device_code").on(table.deviceCodeHash),
    uniqueIndex("idx_device_authorizations_user_code").on(table.userCode),
    index("idx_device_authorizations_expires_at").on(table.expiresAt),
    check(
      "device_authorizations_status_check",
      sql`${table.status} IN ('pending', 'approved', 'denied', 'consumed')`,
    ),
  ],
);

export const deviceRateLimits = sqliteTable(
  "device_rate_limits",
  {
    key: text().notNull(),
    windowStartedAt: text("window_started_at").notNull(),
    attemptCount: integer("attempt_count").notNull(),
  },
  (table) => [primaryKey({ columns: [table.key] })],
);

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
