-- V5：比较记录支持显式 dataset-pair（含 HELICS cosim 结果）。
-- SQLite 不能修改 CHECK/可空性，使用 12-step rebuild；迁移在事务外执行以便切换 foreign_keys。

PRAGMA foreign_keys = OFF;

DROP TRIGGER IF EXISTS live_session_comparisons_insert;

CREATE TABLE run_comparisons_new (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
 baseline_run_id INTEGER REFERENCES simulation_runs(id) ON DELETE RESTRICT,
 candidate_run_id INTEGER REFERENCES simulation_runs(id) ON DELETE RESTRICT,
 baseline_dataset_id INTEGER REFERENCES result_datasets(id) ON DELETE RESTRICT,
 candidate_dataset_id INTEGER REFERENCES result_datasets(id) ON DELETE RESTRICT,
 baseline_snapshot_json TEXT NOT NULL,
 candidate_snapshot_json TEXT NOT NULL,
 compatibility_json TEXT NOT NULL,
 analysis_run_id INTEGER NOT NULL UNIQUE REFERENCES result_analysis_runs(id) ON DELETE RESTRICT,
 created_at_ms INTEGER NOT NULL,
 CHECK(
   (baseline_run_id IS NOT NULL AND candidate_run_id IS NOT NULL
    AND baseline_dataset_id IS NULL AND candidate_dataset_id IS NULL)
   OR (baseline_run_id IS NULL AND candidate_run_id IS NULL
    AND baseline_dataset_id IS NOT NULL AND candidate_dataset_id IS NOT NULL)
 ),
 CHECK(baseline_run_id IS NULL OR baseline_run_id<>candidate_run_id),
 CHECK(baseline_dataset_id IS NULL OR baseline_dataset_id<>candidate_dataset_id)
);

INSERT INTO run_comparisons_new(
 id, session_id, baseline_run_id, candidate_run_id,
 baseline_dataset_id, candidate_dataset_id,
 baseline_snapshot_json, candidate_snapshot_json, compatibility_json,
 analysis_run_id, created_at_ms
)
SELECT
 id, session_id, baseline_run_id, candidate_run_id,
 NULL, NULL,
 baseline_snapshot_json, candidate_snapshot_json, compatibility_json,
 analysis_run_id, created_at_ms
FROM run_comparisons;

DROP TABLE run_comparisons;
ALTER TABLE run_comparisons_new RENAME TO run_comparisons;

CREATE INDEX idx_comparisons_session_time ON run_comparisons(session_id,created_at_ms,id);

CREATE TRIGGER live_session_comparisons_insert BEFORE INSERT ON run_comparisons WHEN NOT EXISTS(SELECT 1 FROM sessions WHERE id=NEW.session_id AND deletion_status='live') BEGIN SELECT RAISE(ABORT,'session is not live'); END;

PRAGMA foreign_key_check;
PRAGMA foreign_keys = ON;
