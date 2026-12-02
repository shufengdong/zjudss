-- 旧删除流程已释放 CAS 引用；残留审计外键会阻止启动 GC。
-- 仅清理已删除结果的索引指针，不再次释放引用，不改变内容 hash 或 dataset 血缘。
UPDATE cosim_result_datasets
SET artifact_id = NULL
WHERE artifact_id IS NOT NULL
  AND (
    deleted_at_ms IS NOT NULL
    OR EXISTS (
      SELECT 1 FROM cosim_runs r
      WHERE r.id = cosim_result_datasets.run_id AND r.deleted_at_ms IS NOT NULL
    )
    OR EXISTS (
      SELECT 1 FROM result_datasets d
      WHERE d.id = cosim_result_datasets.result_dataset_id AND d.deleted_at_ms IS NOT NULL
    )
  );
