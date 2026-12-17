# Cloud database

```sql
CREATE TABLE `accounts` (
	`id` text PRIMARY KEY NOT NULL,
	`user_id` text NOT NULL,
	`provider` text NOT NULL,
	`provider_subject` text NOT NULL,
	`email` text,
	`email_verified` integer DEFAULT 0 NOT NULL,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_accounts_user_id_users_id_fk` FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT "accounts_provider_check" CHECK("provider" IN ('google', 'github'))
);

CREATE TABLE `auth_sessions` (
	`id` text PRIMARY KEY NOT NULL,
	`user_id` text NOT NULL,
	`account_id` text,
	`kind` text DEFAULT 'browser' NOT NULL,
	`token_hash` text,
	`expires_at` text,
	`ip` text,
	`user_agent` text,
	`country` text,
	`last_seen_at` text,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_auth_sessions_user_id_users_id_fk` FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT `fk_auth_sessions_account_id_accounts_id_fk` FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON DELETE SET NULL
);

CREATE TABLE `edges` (
	`id` text PRIMARY KEY NOT NULL,
	`user_id` text NOT NULL,
	`access_scope` text DEFAULT 'private' NOT NULL,
	`name` text NOT NULL,
	`tunnel_url` text NOT NULL,
	`service_credential_hash` text NOT NULL,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`preview_enabled` integer DEFAULT 0 NOT NULL,
	`preview_label` text,
	`preview_base_hostname` text,
	CONSTRAINT `fk_edges_user_id_users_id_fk` FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON DELETE RESTRICT,
	CONSTRAINT "edges_access_scope_check" CHECK("access_scope" IN ('private', 'public')),
	CONSTRAINT "edges_preview_enabled_check" CHECK("preview_enabled" IN (0, 1))
);

CREATE TABLE `devices` (
	`id` text PRIMARY KEY NOT NULL,
	`user_id` text NOT NULL,
	`edge_id` text NOT NULL,
	`handle` text NOT NULL,
	`name` text NOT NULL,
	`e2e_public_key` text,
	`e2e_key_version` integer,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`edge_mode` text DEFAULT 'auto' NOT NULL,
	`last_heartbeat_at` text,
	CONSTRAINT `fk_devices_user_id_users_id_fk` FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT `fk_devices_edge_id_edges_id_fk` FOREIGN KEY (`edge_id`) REFERENCES `edges`(`id`) ON DELETE RESTRICT,
	CONSTRAINT "devices_handle_format_check" CHECK(length("handle") BETWEEN 4 AND 48 AND substr("handle", 1, 1) GLOB '[a-z]' AND "handle" NOT GLOB '*[^a-z0-9_-]*')
);

CREATE TABLE `device_authorizations` (
	`id` text PRIMARY KEY NOT NULL,
	`device_code_hash` text NOT NULL,
	`user_code` text NOT NULL,
	`status` text NOT NULL,
	`user_id` text,
	`expires_at` text NOT NULL,
	`last_polled_at` text,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_device_authorizations_user_id_users_id_fk` FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT "device_authorizations_status_check" CHECK("status" IN ('pending', 'approved', 'denied', 'consumed'))
);

CREATE TABLE `device_rate_limits` (
	`key` text PRIMARY KEY NOT NULL,
	`window_started_at` text NOT NULL,
	`attempt_count` integer NOT NULL
);

CREATE TABLE `edge_tickets` (
	`id` integer PRIMARY KEY,
	`purpose` text NOT NULL,
	`secret_hash` text NOT NULL,
	`user_id` text NOT NULL,
	`expected_edge_id` text NOT NULL,
	`payload` text NOT NULL,
	`expires_at` text NOT NULL,
	`consumed_at` text,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_edge_tickets_user_id_users_id_fk` FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT "edge_tickets_purpose_check" CHECK("purpose" IN ('edge_deployment', 'device_tunnel', 'browser_admission')),
	CONSTRAINT "edge_tickets_payload_json_check" CHECK(json_valid("payload"))
);

CREATE TABLE `users` (
	`id` text PRIMARY KEY NOT NULL,
	`display_name` text,
	`avatar_url` text,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL
);

CREATE TABLE `cowork_inbox_index` (
	`request_id` text PRIMARY KEY NOT NULL,
	`owner_user_id` text NOT NULL,
	`team_id` text NOT NULL,
	`status` text NOT NULL,
	`rejection_reason` text,
	`close_reason` text,
	`channel_id` text NOT NULL,
	`channel_name` text NOT NULL,
	`source_message_id` text NOT NULL,
	`sender_user_id` text NOT NULL,
	`sender_display_name` text NOT NULL,
	`sender_role` text NOT NULL,
	`mention_kind` text DEFAULT 'team_bot' NOT NULL,
	`target_team_bot_id` text NOT NULL,
	`target_device_id` text NOT NULL,
	`target_local_bot_id` text NOT NULL,
	`target_bot_name` text NOT NULL,
	`attachment_count` integer DEFAULT 0 NOT NULL,
	`attachments_json` text DEFAULT '[]' NOT NULL,
	`snapshot_body` text NOT NULL,
	`latest_body` text NOT NULL,
	`latest_message_version` integer NOT NULL,
	`delivered_prompt_text` text,
	`is_self_trigger` integer NOT NULL,
	`source_edited` integer NOT NULL,
	`local_bot_message_id` text,
	`expires_at` text NOT NULL,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	`sync_seq` integer NOT NULL,
	CONSTRAINT `fk_cowork_inbox_index_owner_user_id_users_id_fk` FOREIGN KEY (`owner_user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT `fk_cowork_inbox_index_team_id_teams_id_fk` FOREIGN KEY (`team_id`) REFERENCES `teams`(`id`) ON DELETE CASCADE,
	CONSTRAINT "cowork_inbox_attachments_json_check" CHECK(json_valid("attachments_json")),
	CONSTRAINT "cowork_inbox_status_check" CHECK("status" IN ('pending', 'delivered', 'returned', 'dismissed'))
);

CREATE TABLE `cowork_storage_cleanup_queue` (
	`id` text PRIMARY KEY,
	`team_id` text NOT NULL,
	`target_kind` text NOT NULL,
	`target_path` text NOT NULL,
	`attempts` integer DEFAULT 0 NOT NULL,
	`next_retry_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`last_error` text,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT "cowork_storage_cleanup_kind_check" CHECK("target_kind" IN ('key', 'prefix'))
);

CREATE TABLE `team_bot_bindings` (
	`team_id` text NOT NULL,
	`team_bot_id` text NOT NULL,
	`owner_user_id` text NOT NULL,
	`device_id` text NOT NULL,
	`local_bot_id` text NOT NULL,
	`bot_name` text NOT NULL,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `team_bot_bindings_pk` PRIMARY KEY(`team_id`, `team_bot_id`),
	CONSTRAINT `fk_team_bot_bindings_team_id_teams_id_fk` FOREIGN KEY (`team_id`) REFERENCES `teams`(`id`) ON DELETE CASCADE,
	CONSTRAINT `fk_team_bot_bindings_owner_user_id_users_id_fk` FOREIGN KEY (`owner_user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT `fk_team_bot_bindings_device_id_devices_id_fk` FOREIGN KEY (`device_id`) REFERENCES `devices`(`id`) ON DELETE CASCADE
);

CREATE TABLE `team_invite_routes` (
	`code` text PRIMARY KEY NOT NULL,
	`team_id` text NOT NULL,
	`invite_id` text NOT NULL,
	`expires_at` text,
	`revoked_at` text,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_team_invite_routes_team_id_teams_id_fk` FOREIGN KEY (`team_id`) REFERENCES `teams`(`id`) ON DELETE CASCADE
);

CREATE TABLE `team_memberships` (
	`user_id` text NOT NULL,
	`team_id` text NOT NULL,
	`role` text NOT NULL,
	`status` text NOT NULL,
	`last_channel_id` text,
	`last_visited_at` text,
	`pending_inbox_count` integer DEFAULT 0 NOT NULL,
	`in_progress_inbox_count` integer DEFAULT 0 NOT NULL,
	`completed_inbox_count` integer DEFAULT 0 NOT NULL,
	`unread_attention_count` integer DEFAULT 0 NOT NULL,
	`sync_seq` integer NOT NULL,
	`joined_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `team_memberships_pk` PRIMARY KEY(`user_id`, `team_id`),
	CONSTRAINT `fk_team_memberships_user_id_users_id_fk` FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT `fk_team_memberships_team_id_teams_id_fk` FOREIGN KEY (`team_id`) REFERENCES `teams`(`id`) ON DELETE CASCADE,
	CONSTRAINT "team_memberships_role_check" CHECK("role" IN ('owner', 'member')),
	CONSTRAINT "team_memberships_status_check" CHECK("status" IN ('active', 'left', 'removed')),
	CONSTRAINT "team_memberships_pending_inbox_count_check" CHECK("pending_inbox_count" >= 0),
	CONSTRAINT "team_memberships_in_progress_inbox_count_check" CHECK("in_progress_inbox_count" >= 0),
	CONSTRAINT "team_memberships_completed_inbox_count_check" CHECK("completed_inbox_count" >= 0),
	CONSTRAINT "team_memberships_unread_attention_count_check" CHECK("unread_attention_count" >= 0)
);

CREATE TABLE `teams` (
	`id` text PRIMARY KEY NOT NULL,
	`owner_user_id` text NOT NULL,
	`slug` text NOT NULL,
	`name` text NOT NULL,
	`description` text,
	`avatar_url` text,
	`do_object_id` text NOT NULL,
	`member_count` integer DEFAULT 0 NOT NULL,
	`max_members` integer,
	`storage_quota_bytes` integer,
	`allow_permanent_invites` integer DEFAULT 0 NOT NULL,
	`status` text NOT NULL,
	`sync_seq` integer NOT NULL,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_teams_owner_user_id_users_id_fk` FOREIGN KEY (`owner_user_id`) REFERENCES `users`(`id`) ON DELETE RESTRICT,
	CONSTRAINT "teams_slug_check" CHECK(length("slug") BETWEEN 3 AND 48 AND "slug" NOT GLOB '*[^a-z0-9-]*'),
	CONSTRAINT "teams_status_check" CHECK("status" IN ('active', 'archived', 'deleted')),
	CONSTRAINT "teams_member_count_check" CHECK("member_count" >= 0)
);

CREATE UNIQUE INDEX `idx_accounts_provider_subject` ON `accounts` (`provider`,`provider_subject`);
CREATE UNIQUE INDEX `idx_accounts_user_provider` ON `accounts` (`user_id`,`provider`);
CREATE INDEX `idx_auth_sessions_user_id` ON `auth_sessions` (`user_id`);
CREATE UNIQUE INDEX `idx_auth_sessions_token_hash` ON `auth_sessions` (`token_hash`);
CREATE INDEX `idx_edges_user_id` ON `edges` (`user_id`);
CREATE INDEX `idx_edges_access_scope` ON `edges` (`access_scope`);
CREATE UNIQUE INDEX `idx_edges_preview_base_hostname` ON `edges` (`preview_base_hostname`);
CREATE UNIQUE INDEX `idx_edges_preview_label` ON `edges` (`preview_label`);
CREATE UNIQUE INDEX `idx_edges_tunnel_url` ON `edges` (`tunnel_url`);
CREATE INDEX `idx_devices_user_id` ON `devices` (`user_id`);
CREATE INDEX `idx_devices_edge_id` ON `devices` (`edge_id`);
CREATE UNIQUE INDEX `idx_devices_user_handle` ON `devices` (`user_id`,`handle`);
CREATE UNIQUE INDEX `idx_devices_e2e_public_key` ON `devices` (`e2e_public_key`);
CREATE INDEX `idx_devices_e2e_key_version` ON `devices` (`e2e_key_version`);
CREATE UNIQUE INDEX `idx_device_authorizations_device_code` ON `device_authorizations` (`device_code_hash`);
CREATE UNIQUE INDEX `idx_device_authorizations_user_code` ON `device_authorizations` (`user_code`);
CREATE INDEX `idx_device_authorizations_expires_at` ON `device_authorizations` (`expires_at`);
CREATE UNIQUE INDEX `idx_edge_tickets_secret_hash` ON `edge_tickets` (`secret_hash`);
CREATE INDEX `idx_edge_tickets_expires_at` ON `edge_tickets` (`expires_at`);
CREATE INDEX `idx_cowork_storage_cleanup_retry` ON `cowork_storage_cleanup_queue` (`next_retry_at`);
CREATE INDEX `idx_cowork_inbox_team_message` ON `cowork_inbox_index` (`team_id`,`source_message_id`);
CREATE INDEX `idx_cowork_inbox_owner_status` ON `cowork_inbox_index` (`owner_user_id`,`status`,"created_at" DESC,`request_id`);
CREATE INDEX `idx_cowork_inbox_owner_team` ON `cowork_inbox_index` (`owner_user_id`,`team_id`,`status`,"created_at" DESC);
CREATE INDEX `idx_cowork_inbox_owner_device` ON `cowork_inbox_index` (`owner_user_id`,`target_device_id`,`status`,`created_at`);
CREATE INDEX `idx_cowork_inbox_local_message` ON `cowork_inbox_index` (`owner_user_id`,`local_bot_message_id`) WHERE "cowork_inbox_index"."local_bot_message_id" IS NOT NULL;
CREATE UNIQUE INDEX `idx_team_bot_bindings_team_device_bot` ON `team_bot_bindings` (`team_id`,`device_id`,`local_bot_id`);
CREATE INDEX `idx_team_bot_bindings_owner_device_bot` ON `team_bot_bindings` (`owner_user_id`,`device_id`,`local_bot_id`);
CREATE INDEX `idx_team_bot_bindings_device` ON `team_bot_bindings` (`device_id`);
CREATE UNIQUE INDEX `idx_team_invite_routes_team_invite` ON `team_invite_routes` (`team_id`,`invite_id`);
CREATE INDEX `idx_team_invite_routes_expires_at` ON `team_invite_routes` (`expires_at`) WHERE "team_invite_routes"."expires_at" IS NOT NULL;
CREATE INDEX `idx_team_memberships_user_active` ON `team_memberships` (`user_id`,"last_visited_at" DESC,"joined_at" DESC) WHERE "team_memberships"."status" = 'active';
CREATE INDEX `idx_team_memberships_team_active` ON `team_memberships` (`team_id`) WHERE "team_memberships"."status" = 'active';
CREATE UNIQUE INDEX `idx_teams_slug` ON `teams` (`slug`);
CREATE UNIQUE INDEX `idx_teams_do_object_id` ON `teams` (`do_object_id`);
CREATE INDEX `idx_teams_owner_user_id` ON `teams` (`owner_user_id`);

CREATE TABLE `cowork_attention_index` (
	`id` text PRIMARY KEY NOT NULL,
	`user_id` text NOT NULL,
	`team_id` text NOT NULL,
	`channel_id` text NOT NULL,
	`channel_name` text NOT NULL,
	`attention_kind` text NOT NULL,
	`message_id` text NOT NULL,
	`message_seq` integer NOT NULL,
	`actor_user_id` text NOT NULL,
	`actor_display_name` text NOT NULL,
	`preview_text` text NOT NULL,
	`unread_count` integer DEFAULT 1 NOT NULL,
	`sync_seq` integer NOT NULL,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_cowork_attention_index_user_id_users_id_fk` FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT `fk_cowork_attention_index_team_id_teams_id_fk` FOREIGN KEY (`team_id`) REFERENCES `teams`(`id`) ON DELETE CASCADE,
	CONSTRAINT "cowork_attention_kind_check" CHECK("attention_kind" IN ('mention', 'dm')),
	CONSTRAINT "cowork_attention_unread_count_check" CHECK("unread_count" >= 1)
);

CREATE INDEX `idx_cowork_attention_team_message` ON `cowork_attention_index` (`team_id`,`message_id`);
CREATE INDEX `idx_cowork_attention_user_created` ON `cowork_attention_index` (`user_id`,"created_at" DESC,`id`);
CREATE INDEX `idx_cowork_attention_user_channel` ON `cowork_attention_index` (`user_id`,`team_id`,`channel_id`,`message_seq`);

CREATE TABLE `cowork_device_unbind_queue` (
	`device_id` text NOT NULL,
	`user_id` text NOT NULL,
	CONSTRAINT `cowork_device_unbind_queue_pk` PRIMARY KEY(`device_id`, `user_id`)
);

CREATE TABLE `webhook_routes` (
	`token_hash` text PRIMARY KEY NOT NULL,
	`device_id` text NOT NULL,
	`hook_id` text NOT NULL,
	CONSTRAINT `fk_webhook_routes_device_id_devices_id_fk` FOREIGN KEY (`device_id`) REFERENCES `devices`(`id`) ON DELETE CASCADE
);
CREATE UNIQUE INDEX `idx_webhook_routes_device_hook` ON `webhook_routes` (`device_id`,`hook_id`);
```
