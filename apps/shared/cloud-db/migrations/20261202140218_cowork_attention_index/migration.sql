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
--> statement-breakpoint
CREATE INDEX `idx_cowork_attention_user_created` ON `cowork_attention_index` (`user_id`,"created_at" DESC,`id`);--> statement-breakpoint
CREATE INDEX `idx_cowork_attention_user_channel` ON `cowork_attention_index` (`user_id`,`team_id`,`channel_id`,`message_seq`);