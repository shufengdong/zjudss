PRAGMA foreign_keys = OFF;

DROP VIEW IF EXISTS result_dataset_sources;
DROP TRIGGER IF EXISTS tombstone_run_results;

ALTER TABLE cosim_result_datasets DROP COLUMN result_dataset_id;

DELETE FROM result_datasets WHERE cosim_run_id IS NOT NULL;

CREATE TABLE result_datasets_old (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 run_id INTEGER REFERENCES simulation_runs(id) ON DELETE CASCADE,
 analysis_run_id INTEGER REFERENCES result_analysis_runs(id) ON DELETE CASCADE,
 artifact_id INTEGER REFERENCES artifacts(id),
 result_name TEXT NOT NULL,
 schema_json TEXT NOT NULL,
 schema_hash TEXT NOT NULL,
 row_count INTEGER NOT NULL CHECK(row_count>=0),
 size_bytes INTEGER NOT NULL CHECK(size_bytes>=0),
 created_at_ms INTEGER NOT NULL,
 deleted_at_ms INTEGER,
 tombstone_json TEXT,
 CHECK((run_id IS NOT NULL)<>(analysis_run_id IS NOT NULL)),
 CHECK((deleted_at_ms IS NULL AND artifact_id IS NOT NULL AND tombstone_json IS NULL)
    OR (deleted_at_ms IS NOT NULL AND artifact_id IS NULL AND tombstone_json IS NOT NULL)),
 UNIQUE(run_id,result_name),
 UNIQUE(analysis_run_id,result_name)
);

INSERT INTO result_datasets_old(
 id, run_id, analysis_run_id, artifact_id, result_name, schema_json, schema_hash,
 row_count, size_bytes, created_at_ms, deleted_at_ms, tombstone_json
)
SELECT
 id, run_id, analysis_run_id, artifact_id, result_name, schema_json, schema_hash,
 row_count, size_bytes, created_at_ms, deleted_at_ms, tombstone_json
FROM result_datasets;

DROP TABLE result_datasets;
ALTER TABLE result_datasets_old RENAME TO result_datasets;

CREATE INDEX idx_result_datasets_run ON result_datasets(run_id,id);
CREATE INDEX idx_result_datasets_analysis ON result_datasets(analysis_run_id,id);

CREATE TRIGGER tombstone_run_results AFTER UPDATE OF deleted_at_ms ON simulation_runs
WHEN OLD.deleted_at_ms IS NULL AND NEW.deleted_at_ms IS NOT NULL BEGIN
 UPDATE result_datasets SET artifact_id=NULL,deleted_at_ms=NEW.deleted_at_ms,
   tombstone_json=COALESCE(tombstone_json,json_object('resultName',result_name,'runId',NEW.id))
 WHERE run_id=NEW.id AND deleted_at_ms IS NULL;
END;

PRAGMA foreign_key_check;
PRAGMA foreign_keys = ON;
