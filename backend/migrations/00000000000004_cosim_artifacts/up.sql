-- 联仿运行冻结输入并通过用户 CAS artifact 发布结果；保留已有运行元数据。
ALTER TABLE cosim_runs ADD COLUMN input_snapshot_json TEXT NOT NULL DEFAULT '{}';
ALTER TABLE cosim_result_datasets ADD COLUMN artifact_id INTEGER REFERENCES artifacts(id);
CREATE UNIQUE INDEX idx_cosim_runs_work_dir ON cosim_runs(work_dir) WHERE input_snapshot_json <> '{}';
