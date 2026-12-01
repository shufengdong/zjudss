PRAGMA foreign_keys = OFF;

DROP TRIGGER IF EXISTS live_session_comparisons_insert;

-- dataset-pair 记录在旧 schema 中没有可表达的列；回滚时保留 run-based 比较。
DELETE FROM run_comparisons WHERE baseline_dataset_id IS NOT NULL;

CREATE TABLE run_comparisons_old (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
 baseline_run_id INTEGER NOT NULL REFERENCES simulation_runs(id) ON DELETE RESTRICT,
 candidate_run_id INTEGER NOT NULL REFERENCES simulation_runs(id) ON DELETE RESTRICT,
 baseline_snapshot_json TEXT NOT NULL,
 candidate_snapshot_json TEXT NOT NULL,
 compatibility_json TEXT NOT NULL,
 analysis_run_id INTEGER NOT NULL UNIQUE REFERENCES result_analysis_runs(id) ON DELETE RESTRICT,
 created_at_ms INTEGER NOT NULL,
 CHECK(baseline_run_id<>candidate_run_id)
);

INSERT INTO run_comparisons_old(
 id, session_id, baseline_run_id, candidate_run_id,
 baseline_snapshot_json, candidate_snapshot_json, compatibility_json,
 analysis_run_id, created_at_ms
)
SELECT
 id, session_id, baseline_run_id, candidate_run_id,
 baseline_snapshot_json, candidate_snapshot_json, compatibility_json,
 analysis_run_id, created_at_ms
FROM run_comparisons;

DROP TABLE run_comparisons;
ALTER TABLE run_comparisons_old RENAME TO run_comparisons;

CREATE INDEX idx_comparisons_session_time ON run_comparisons(session_id,created_at_ms,id);

CREATE TRIGGER live_session_comparisons_insert BEFORE INSERT ON run_comparisons WHEN NOT EXISTS(SELECT 1 FROM sessions WHERE id=NEW.session_id AND deletion_status='live') BEGIN SELECT RAISE(ABORT,'session is not live'); END;

PRAGMA foreign_key_check;
PRAGMA foreign_keys = ON;
