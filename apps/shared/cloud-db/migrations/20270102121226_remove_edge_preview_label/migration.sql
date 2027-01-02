UPDATE `edges` SET `preview_enabled` = 0 WHERE `preview_label` IS NOT NULL AND `preview_base_hostname` IS NULL;--> statement-breakpoint
DROP INDEX IF EXISTS `idx_edges_preview_label`;--> statement-breakpoint
ALTER TABLE `edges` DROP COLUMN `preview_label`;