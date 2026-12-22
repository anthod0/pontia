CREATE TABLE session_runtimes_new (
    runtime_id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('starting', 'running', 'exited')),
    start_command TEXT,
    process_fingerprint TEXT,
    created_at TEXT NOT NULL
);

INSERT INTO session_runtimes_new
SELECT runtime_id, session_id, role, state, start_command,
       process_fingerprint, created_at
FROM session_runtimes;

DROP TABLE session_runtimes;
ALTER TABLE session_runtimes_new RENAME TO session_runtimes;
CREATE INDEX idx_session_runtimes_session ON session_runtimes(session_id);
