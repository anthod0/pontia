ALTER TABLE `edges` ADD `preview_base_hostname` text;--> statement-breakpoint
CREATE UNIQUE INDEX `idx_edges_preview_base_hostname` ON `edges` (`preview_base_hostname`);