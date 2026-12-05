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
--> statement-breakpoint
ALTER TABLE `cowork_inbox_index` ADD `attachment_count` integer DEFAULT 0 NOT NULL;--> statement-breakpoint
ALTER TABLE `cowork_inbox_index` ADD `attachments_json` text DEFAULT '[]' NOT NULL CONSTRAINT "cowork_inbox_attachments_json_check" CHECK(json_valid("attachments_json"));--> statement-breakpoint
ALTER TABLE `teams` ADD `storage_quota_bytes` integer;--> statement-breakpoint
CREATE INDEX `idx_cowork_storage_cleanup_retry` ON `cowork_storage_cleanup_queue` (`next_retry_at`);
