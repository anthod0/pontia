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
    previewBaseHostname: text("preview_base_hostname"),
    previewLabel: text("preview_label"),
    previewEnabled: integer("preview_enabled").notNull().default(0),
  },
  (table) => [
    primaryKey({ columns: [table.id] }),
    index("idx_edges_user_id").on(table.userId),
    index("idx_edges_access_scope").on(table.accessScope),
    uniqueIndex("idx_edges_preview_base_hostname").on(table.previewBaseHostname),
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

export const webhookRoutes = sqliteTable(
  "webhook_routes",
  {
    tokenHash: text("token_hash").notNull(),
    deviceId: text("device_id")
      .notNull()
      .references(() => devices.id, { onDelete: "cascade" }),
    hookId: text("hook_id").notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.tokenHash] }),
    uniqueIndex("idx_webhook_routes_device_hook").on(table.deviceId, table.hookId),
  ],
);
