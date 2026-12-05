ALTER TABLE `edges` ADD `preview_label` text;--> statement-breakpoint
CREATE UNIQUE INDEX `idx_edges_preview_label` ON `edges` (`preview_label`);--> statement-breakpoint
UPDATE edges SET preview_label = (
    SELECT label FROM (
      SELECT substr(url, 7, instr(url, '.') - 7) AS label,
             substr(url, instr(url, '.')) AS suffix
      FROM (SELECT lower(edges.tunnel_url) AS url)
      WHERE url GLOB 'wss://*'
    )
    WHERE length(label) BETWEEN 1 AND 63
      AND label NOT GLOB '*[^a-z0-9-]*' AND label NOT GLOB '-*' AND label NOT GLOB '*-'
      AND (suffix = '.edge.pontia.dev/tunnel' OR (
        CAST(substr(suffix, 18) AS INTEGER) BETWEEN 1 AND 65535
        AND suffix = printf('.edge.pontia.dev:%d/tunnel', CAST(substr(suffix, 18) AS INTEGER))
      ))
) WHERE lower(tunnel_url) GLOB 'wss://*.edge.pontia.dev[/:]*';
