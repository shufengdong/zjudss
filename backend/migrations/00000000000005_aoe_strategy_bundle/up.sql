-- V5：普通 DataFrame 资源与不可变 AOE 策略包共用 data_resources 生命周期。
-- resource_kind 追加在表尾，保持既有 SELECT * 的列顺序兼容。

ALTER TABLE data_resources ADD COLUMN resource_kind TEXT NOT NULL DEFAULT 'dataframe'
    CHECK(resource_kind IN ('dataframe','aoe_strategy_bundle'));

CREATE INDEX idx_data_resources_kind
    ON data_resources(session_id, resource_kind, created_at_ms DESC);

DROP TRIGGER immutable_data_resource_payload;
CREATE TRIGGER immutable_data_resource_payload
BEFORE UPDATE OF normalized_artifact_id,source_artifact_id,schema_json,schema_hash,row_count,source_kind,source_batch_id,lineage_json,resource_kind
ON data_resources
WHEN NOT (
 OLD.status!='deleted' AND NEW.status='deleted'
 AND NEW.normalized_artifact_id IS NULL AND NEW.source_artifact_id IS NULL
 AND NEW.schema_json IS OLD.schema_json AND NEW.schema_hash IS OLD.schema_hash
 AND NEW.row_count IS OLD.row_count AND NEW.source_kind IS OLD.source_kind
 AND NEW.source_batch_id IS OLD.source_batch_id AND NEW.lineage_json IS OLD.lineage_json
 AND NEW.resource_kind IS OLD.resource_kind
)
BEGIN
 SELECT RAISE(ABORT,'data resource payload is immutable');
END;
