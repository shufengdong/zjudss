-- SQLite 不能原地修改 CHECK；重建分析输入与血缘表，允许 active_model 来源。
CREATE TABLE result_analysis_inputs_new (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 analysis_run_id INTEGER NOT NULL REFERENCES result_analysis_runs(id) ON DELETE CASCADE,
 dataset_id INTEGER REFERENCES result_datasets(id) ON DELETE RESTRICT,
 resource_id TEXT REFERENCES data_resources(id) ON DELETE RESTRICT,
 alias TEXT NOT NULL,
 ordinal INTEGER NOT NULL,
 source_name TEXT NOT NULL,
 source_schema_json TEXT NOT NULL,
 source_schema_hash TEXT NOT NULL,
 source_content_hash TEXT NOT NULL,
 source_producer_json TEXT NOT NULL,
 source_kind TEXT NOT NULL DEFAULT 'dataset',
 model_version_id INTEGER,
 model_dataframe_id INTEGER,
 CHECK(
  (source_kind = 'dataset' AND dataset_id IS NOT NULL AND resource_id IS NULL
     AND model_version_id IS NULL AND model_dataframe_id IS NULL)
  OR (source_kind = 'data_resource' AND dataset_id IS NULL AND resource_id IS NOT NULL
     AND model_version_id IS NULL AND model_dataframe_id IS NULL)
  OR (source_kind = 'active_model' AND dataset_id IS NULL AND resource_id IS NULL
     AND model_version_id IS NOT NULL AND model_dataframe_id IS NOT NULL)
 )
);
INSERT INTO result_analysis_inputs_new(
 id, analysis_run_id, dataset_id, resource_id, alias, ordinal,
 source_name, source_schema_json, source_schema_hash, source_content_hash,
 source_producer_json, source_kind, model_version_id, model_dataframe_id
)
SELECT
 id, analysis_run_id, dataset_id, resource_id, alias, ordinal,
 source_name, source_schema_json, source_schema_hash, source_content_hash,
 source_producer_json, source_kind, model_version_id, model_dataframe_id
FROM result_analysis_inputs;
DROP TABLE result_analysis_inputs;
ALTER TABLE result_analysis_inputs_new RENAME TO result_analysis_inputs;

CREATE TABLE dataset_lineage_snapshots_new (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 derived_dataset_id INTEGER NOT NULL REFERENCES result_datasets(id) ON DELETE CASCADE,
 source_dataset_id INTEGER REFERENCES result_datasets(id) ON DELETE RESTRICT,
 source_resource_id TEXT REFERENCES data_resources(id) ON DELETE RESTRICT,
 source_name TEXT NOT NULL,
 source_schema_json TEXT NOT NULL,
 source_schema_hash TEXT NOT NULL,
 source_content_hash TEXT NOT NULL,
 source_producer_json TEXT NOT NULL,
 created_at_ms INTEGER NOT NULL,
 source_kind TEXT NOT NULL DEFAULT 'dataset',
 model_version_id INTEGER,
 model_dataframe_id INTEGER,
 CHECK(
  (source_kind = 'dataset' AND source_dataset_id IS NOT NULL AND source_resource_id IS NULL
     AND model_version_id IS NULL AND model_dataframe_id IS NULL)
  OR (source_kind = 'data_resource' AND source_dataset_id IS NULL AND source_resource_id IS NOT NULL
     AND model_version_id IS NULL AND model_dataframe_id IS NULL)
  OR (source_kind = 'active_model' AND source_dataset_id IS NULL AND source_resource_id IS NULL
     AND model_version_id IS NOT NULL AND model_dataframe_id IS NOT NULL)
 )
);
INSERT INTO dataset_lineage_snapshots_new(
 id, derived_dataset_id, source_dataset_id, source_resource_id, source_name,
 source_schema_json, source_schema_hash, source_content_hash, source_producer_json,
 created_at_ms, source_kind, model_version_id, model_dataframe_id
)
SELECT
 id, derived_dataset_id, source_dataset_id, source_resource_id, source_name,
 source_schema_json, source_schema_hash, source_content_hash, source_producer_json,
 created_at_ms, source_kind, model_version_id, model_dataframe_id
FROM dataset_lineage_snapshots;
DROP TABLE dataset_lineage_snapshots;
ALTER TABLE dataset_lineage_snapshots_new RENAME TO dataset_lineage_snapshots;
