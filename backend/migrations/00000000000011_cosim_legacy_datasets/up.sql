-- 已被旧代码迁入 CAS 的历史结果只持有一份引用；补齐普通结果索引，不重复 retain。
INSERT INTO result_datasets(
 cosim_run_id, artifact_id, result_name, schema_json, schema_hash,
 row_count, size_bytes, created_at_ms
)
SELECT d.run_id, d.artifact_id, d.dataset, d.schema_json, d.schema_hash,
       d.row_count, d.size_bytes, d.created_at_ms
FROM cosim_result_datasets d JOIN cosim_runs r ON r.id=d.run_id
WHERE d.artifact_id IS NOT NULL AND d.result_dataset_id IS NULL
  AND d.deleted_at_ms IS NULL AND r.deleted_at_ms IS NULL AND r.status='succeeded'
  AND NOT EXISTS (
    SELECT 1 FROM result_datasets result
    WHERE result.cosim_run_id=d.run_id AND result.result_name=d.dataset
  );

UPDATE cosim_result_datasets
SET result_dataset_id=(
 SELECT result.id FROM result_datasets result
 WHERE result.cosim_run_id=cosim_result_datasets.run_id
   AND result.result_name=cosim_result_datasets.dataset
   AND result.deleted_at_ms IS NULL
)
WHERE artifact_id IS NOT NULL AND result_dataset_id IS NULL AND deleted_at_ms IS NULL
  AND EXISTS (
    SELECT 1 FROM cosim_runs r
    WHERE r.id=cosim_result_datasets.run_id AND r.deleted_at_ms IS NULL AND r.status='succeeded'
  );
