-- 仅回退新增字段，不删除已有运行。
DROP INDEX idx_cosim_runs_work_dir;
ALTER TABLE cosim_result_datasets DROP COLUMN artifact_id;
ALTER TABLE cosim_runs DROP COLUMN input_snapshot_json;
