DELETE FROM `team_invite_routes`;--> statement-breakpoint
ALTER TABLE `team_invite_routes` RENAME COLUMN `code_hash` TO `code`;
