DROP TABLE IF EXISTS cosim_run_deletion_previews;
ALTER TABLE cosim_result_datasets DROP COLUMN deleted_at_ms;
ALTER TABLE cosim_runs DROP COLUMN tombstone_json;
ALTER TABLE cosim_runs DROP COLUMN deleted_at_ms;
