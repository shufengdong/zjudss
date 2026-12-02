-- V5：HELICS 运行删除预览、终态 tombstone 与 artifact 清理。
ALTER TABLE cosim_runs ADD COLUMN deleted_at_ms INTEGER;
ALTER TABLE cosim_runs ADD COLUMN tombstone_json TEXT;
ALTER TABLE cosim_result_datasets ADD COLUMN deleted_at_ms INTEGER;

CREATE TABLE cosim_run_deletion_previews (
 token_hash TEXT PRIMARY KEY CHECK(length(token_hash)=64),
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 run_id INTEGER NOT NULL REFERENCES cosim_runs(id) ON DELETE CASCADE,
 impact_hash TEXT NOT NULL CHECK(length(impact_hash)=64),
 impact_json TEXT NOT NULL,
 expires_at_ms INTEGER NOT NULL,
 created_at_ms INTEGER NOT NULL
);
CREATE INDEX idx_cosim_run_deletion_previews_expiry ON cosim_run_deletion_previews(expires_at_ms);
