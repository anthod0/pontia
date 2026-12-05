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
	`target_team_bot_id` text NOT NULL,
	`target_device_id` text NOT NULL,
	`target_local_bot_id` text NOT NULL,
	`target_bot_name` text NOT NULL,
	`snapshot_body` text NOT NULL,
	`latest_body` text NOT NULL,
	`latest_message_version` integer NOT NULL,
	`delivered_prompt_text` text,
	`is_self_trigger` integer NOT NULL,
	`source_edited` integer NOT NULL,
	`local_bot_message_id` text,
	`local_reply_count` integer DEFAULT 0 NOT NULL,
	`expires_at` text NOT NULL,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	`sync_seq` integer NOT NULL,
	CONSTRAINT `fk_cowork_inbox_index_owner_user_id_users_id_fk` FOREIGN KEY (`owner_user_id`) REFERENCES `users`(`id`) ON DELETE CASCADE,
	CONSTRAINT `fk_cowork_inbox_index_team_id_teams_id_fk` FOREIGN KEY (`team_id`) REFERENCES `teams`(`id`) ON DELETE CASCADE,
	CONSTRAINT "cowork_inbox_status_check" CHECK("status" IN ('pending', 'delivered', 'returned', 'dismissed'))
);
--> statement-breakpoint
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
--> statement-breakpoint
CREATE TABLE `team_invite_routes` (
	`code_hash` text PRIMARY KEY NOT NULL,
	`team_id` text NOT NULL,
	`invite_id` text NOT NULL,
	`expires_at` text,
	`revoked_at` text,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_team_invite_routes_team_id_teams_id_fk` FOREIGN KEY (`team_id`) REFERENCES `teams`(`id`) ON DELETE CASCADE
);
--> statement-breakpoint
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
--> statement-breakpoint
CREATE TABLE `teams` (
	`id` text PRIMARY KEY NOT NULL,
	`owner_user_id` text NOT NULL,
	`slug` text NOT NULL,
	`name` text NOT NULL,
	`description` text,
	`avatar_url` text,
	`do_object_id` text NOT NULL,
	`member_count` integer DEFAULT 0 NOT NULL,
	`status` text NOT NULL,
	`sync_seq` integer NOT NULL,
	`created_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	`updated_at` text DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) NOT NULL,
	CONSTRAINT `fk_teams_owner_user_id_users_id_fk` FOREIGN KEY (`owner_user_id`) REFERENCES `users`(`id`) ON DELETE RESTRICT,
	CONSTRAINT "teams_slug_check" CHECK(length("slug") BETWEEN 3 AND 48 AND "slug" NOT GLOB '*[^a-z0-9-]*'),
	CONSTRAINT "teams_status_check" CHECK("status" IN ('active', 'archived', 'deleted')),
	CONSTRAINT "teams_member_count_check" CHECK("member_count" >= 0)
);
--> statement-breakpoint
CREATE INDEX `idx_cowork_inbox_owner_status` ON `cowork_inbox_index` (`owner_user_id`,`status`,"created_at" DESC,`request_id`);--> statement-breakpoint
CREATE INDEX `idx_cowork_inbox_owner_team` ON `cowork_inbox_index` (`owner_user_id`,`team_id`,`status`,"created_at" DESC);--> statement-breakpoint
CREATE INDEX `idx_cowork_inbox_owner_device` ON `cowork_inbox_index` (`owner_user_id`,`target_device_id`,`status`,`created_at`);--> statement-breakpoint
CREATE INDEX `idx_cowork_inbox_local_message` ON `cowork_inbox_index` (`owner_user_id`,`local_bot_message_id`) WHERE "cowork_inbox_index"."local_bot_message_id" IS NOT NULL;--> statement-breakpoint
CREATE UNIQUE INDEX `idx_team_bot_bindings_team_device_bot` ON `team_bot_bindings` (`team_id`,`device_id`,`local_bot_id`);--> statement-breakpoint
CREATE INDEX `idx_team_bot_bindings_owner_device_bot` ON `team_bot_bindings` (`owner_user_id`,`device_id`,`local_bot_id`);--> statement-breakpoint
CREATE INDEX `idx_team_bot_bindings_device` ON `team_bot_bindings` (`device_id`);--> statement-breakpoint
CREATE UNIQUE INDEX `idx_team_invite_routes_team_invite` ON `team_invite_routes` (`team_id`,`invite_id`);--> statement-breakpoint
CREATE INDEX `idx_team_invite_routes_expires_at` ON `team_invite_routes` (`expires_at`) WHERE "team_invite_routes"."expires_at" IS NOT NULL;--> statement-breakpoint
CREATE INDEX `idx_team_memberships_user_active` ON `team_memberships` (`user_id`,"last_visited_at" DESC,"joined_at" DESC) WHERE "team_memberships"."status" = 'active';--> statement-breakpoint
CREATE INDEX `idx_team_memberships_team_active` ON `team_memberships` (`team_id`) WHERE "team_memberships"."status" = 'active';--> statement-breakpoint
CREATE UNIQUE INDEX `idx_teams_slug` ON `teams` (`slug`);--> statement-breakpoint
CREATE UNIQUE INDEX `idx_teams_do_object_id` ON `teams` (`do_object_id`);--> statement-breakpoint
CREATE INDEX `idx_teams_owner_user_id` ON `teams` (`owner_user_id`);