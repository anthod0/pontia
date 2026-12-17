CREATE TABLE `webhook_routes` (
	`token_hash` text PRIMARY KEY NOT NULL,
	`device_id` text NOT NULL,
	`hook_id` text NOT NULL,
	CONSTRAINT `fk_webhook_routes_device_id_devices_id_fk` FOREIGN KEY (`device_id`) REFERENCES `devices`(`id`) ON DELETE CASCADE
);
--> statement-breakpoint
CREATE UNIQUE INDEX `idx_webhook_routes_device_hook` ON `webhook_routes` (`device_id`,`hook_id`);