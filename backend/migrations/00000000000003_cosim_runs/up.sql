-- Z6：HELICS 联合仿真运行与结果 dataset。
-- 结果文件保存在 DATA_DIR/cosim-runs/<run>/result 下的不可变运行目录。

CREATE TABLE cosim_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    study_id INTEGER NOT NULL REFERENCES cosim_studies(id) ON DELETE CASCADE,
    study_revision INTEGER NOT NULL CHECK(study_revision>0),
    client_run_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('queued','running','succeeded','failed','cancelled')),
    stage TEXT NOT NULL,
    helics_snapshot_id TEXT NOT NULL,
    config_sha256 TEXT NOT NULL CHECK(length(config_sha256)=64),
    work_dir TEXT NOT NULL,
    result_dir TEXT NOT NULL,
    report_dir TEXT NOT NULL,
    manifest_json TEXT,
    error_json TEXT,
    created_at_ms INTEGER NOT NULL,
    started_at_ms INTEGER,
    finished_at_ms INTEGER,
    UNIQUE(session_id, client_run_id)
);
CREATE INDEX idx_cosim_runs_session ON cosim_runs(session_id, created_at_ms, id);
CREATE INDEX idx_cosim_runs_study ON cosim_runs(study_id, id);

CREATE TABLE cosim_result_datasets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id INTEGER NOT NULL REFERENCES cosim_runs(id) ON DELETE CASCADE,
    dataset TEXT NOT NULL,
    file_name TEXT NOT NULL,
    schema_json TEXT NOT NULL,
    schema_hash TEXT NOT NULL,
    row_count INTEGER NOT NULL CHECK(row_count>=0),
    size_bytes INTEGER NOT NULL CHECK(size_bytes>=0),
    sha256 TEXT NOT NULL CHECK(length(sha256)=64),
    created_at_ms INTEGER NOT NULL,
    UNIQUE(run_id, dataset)
);
CREATE INDEX idx_cosim_result_datasets_run ON cosim_result_datasets(run_id, id);
