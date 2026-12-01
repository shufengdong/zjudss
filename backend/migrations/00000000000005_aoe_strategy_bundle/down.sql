DROP INDEX idx_data_resources_kind;

DROP TRIGGER immutable_data_resource_payload;
CREATE TRIGGER immutable_data_resource_payload
BEFORE UPDATE OF normalized_artifact_id,source_artifact_id,schema_json,schema_hash,row_count,source_kind,source_batch_id,lineage_json
ON data_resources
WHEN NOT (
 OLD.status!='deleted' AND NEW.status='deleted'
 AND NEW.normalized_artifact_id IS NULL AND NEW.source_artifact_id IS NULL
 AND NEW.schema_json IS OLD.schema_json AND NEW.schema_hash IS OLD.schema_hash
 AND NEW.row_count IS OLD.row_count AND NEW.source_kind IS OLD.source_kind
 AND NEW.source_batch_id IS OLD.source_batch_id AND NEW.lineage_json IS OLD.lineage_json
)
BEGIN
 SELECT RAISE(ABORT,'data resource payload is immutable');
END;

ALTER TABLE data_resources DROP COLUMN resource_kind;
