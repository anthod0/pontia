ALTER TABLE workflows ADD COLUMN definition_revision INTEGER NOT NULL DEFAULT 1
    CHECK (definition_revision >= 1);
ALTER TABLE workflows ADD COLUMN cancelled_at TEXT;
ALTER TABLE workflows ADD COLUMN report_revision INTEGER NOT NULL DEFAULT 0
    CHECK (report_revision >= 0);
ALTER TABLE workflows ADD COLUMN delivered_report_revision INTEGER NOT NULL DEFAULT 0
    CHECK (delivered_report_revision >= 0 AND delivered_report_revision <= report_revision);
ALTER TABLE workflows DROP COLUMN last_report_sequence;
