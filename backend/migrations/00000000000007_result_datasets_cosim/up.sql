-- V5：HELICS 联合仿真结果进入普通 result_datasets。
-- SQLite 不能修改 CHECK，使用 12-step rebuild；迁移在事务外执行以便切换 foreign_keys。

PRAGMA foreign_keys = OFF;

DROP TRIGGER IF EXISTS tombstone_run_results;

CREATE TABLE result_datasets_new (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 run_id INTEGER REFERENCES simulation_runs(id) ON DELETE CASCADE,
 analysis_run_id INTEGER REFERENCES result_analysis_runs(id) ON DELETE CASCADE,
 cosim_run_id INTEGER REFERENCES cosim_runs(id) ON DELETE CASCADE,
 artifact_id INTEGER REFERENCES artifacts(id),
 result_name TEXT NOT NULL,
 schema_json TEXT NOT NULL,
 schema_hash TEXT NOT NULL,
 row_count INTEGER NOT NULL CHECK(row_count>=0),
 size_bytes INTEGER NOT NULL CHECK(size_bytes>=0),
 created_at_ms INTEGER NOT NULL,
 deleted_at_ms INTEGER,
 tombstone_json TEXT,
 CHECK(
   (run_id IS NOT NULL AND analysis_run_id IS NULL AND cosim_run_id IS NULL)
   OR (run_id IS NULL AND analysis_run_id IS NOT NULL AND cosim_run_id IS NULL)
   OR (run_id IS NULL AND analysis_run_id IS NULL AND cosim_run_id IS NOT NULL)
 ),
 CHECK((deleted_at_ms IS NULL AND artifact_id IS NOT NULL AND tombstone_json IS NULL)
    OR (deleted_at_ms IS NOT NULL AND artifact_id IS NULL AND tombstone_json IS NOT NULL)),
 UNIQUE(run_id,result_name),
 UNIQUE(analysis_run_id,result_name),
 UNIQUE(cosim_run_id,result_name)
);

INSERT INTO result_datasets_new(
 id, run_id, analysis_run_id, cosim_run_id, artifact_id, result_name,
 schema_json, schema_hash, row_count, size_bytes, created_at_ms,
 deleted_at_ms, tombstone_json
)
SELECT
 id, run_id, analysis_run_id, NULL, artifact_id, result_name,
 schema_json, schema_hash, row_count, size_bytes, created_at_ms,
 deleted_at_ms, tombstone_json
FROM result_datasets;

DROP TABLE result_datasets;
ALTER TABLE result_datasets_new RENAME TO result_datasets;

CREATE INDEX idx_result_datasets_run ON result_datasets(run_id,id);
CREATE INDEX idx_result_datasets_analysis ON result_datasets(analysis_run_id,id);
CREATE INDEX idx_result_datasets_cosim ON result_datasets(cosim_run_id,id);

CREATE TRIGGER tombstone_run_results AFTER UPDATE OF deleted_at_ms ON simulation_runs
WHEN OLD.deleted_at_ms IS NULL AND NEW.deleted_at_ms IS NOT NULL BEGIN
 UPDATE result_datasets SET artifact_id=NULL,deleted_at_ms=NEW.deleted_at_ms,
   tombstone_json=COALESCE(tombstone_json,json_object('resultName',result_name,'runId',NEW.id))
 WHERE run_id=NEW.id AND deleted_at_ms IS NULL;
END;

ALTER TABLE cosim_result_datasets ADD COLUMN result_dataset_id INTEGER REFERENCES result_datasets(id) ON DELETE SET NULL;

INSERT INTO result_datasets(
 run_id, analysis_run_id, cosim_run_id, artifact_id, result_name,
 schema_json, schema_hash, row_count, size_bytes, created_at_ms,
 deleted_at_ms, tombstone_json
)
SELECT
 NULL, NULL, d.run_id, d.artifact_id, d.dataset,
 d.schema_json, d.schema_hash, d.row_count, d.size_bytes, d.created_at_ms,
 NULL, NULL
FROM cosim_result_datasets d
WHERE d.artifact_id IS NOT NULL
  AND NOT EXISTS (
    SELECT 1 FROM result_datasets r
    WHERE r.cosim_run_id=d.run_id AND r.result_name=d.dataset
  );

UPDATE cosim_result_datasets
SET result_dataset_id = (
  SELECT r.id FROM result_datasets r
  WHERE r.cosim_run_id=cosim_result_datasets.run_id
    AND r.result_name=cosim_result_datasets.dataset
)
WHERE artifact_id IS NOT NULL AND result_dataset_id IS NULL;

CREATE VIEW result_dataset_sources AS
SELECT d.id AS dataset_id,
       COALESCE(r.session_id, a.session_id, c.session_id) AS session_id,
       d.run_id,
       d.analysis_run_id,
       d.cosim_run_id,
       r.model_version_id AS model_version_id
FROM result_datasets d
LEFT JOIN simulation_runs r ON r.id=d.run_id
LEFT JOIN result_analysis_runs a ON a.id=d.analysis_run_id
LEFT JOIN cosim_runs c ON c.id=d.cosim_run_id;

PRAGMA foreign_key_check;
PRAGMA foreign_keys = ON;
