-- Z5：多网络 HELICS 联合仿真研究配置。
-- 配置正文使用服务端校验的 JSON；每个 revision 另存不可变快照与 hash。

CREATE TABLE cosim_studies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    template_case_id TEXT NOT NULL,
    helics_snapshot_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('draft','ready_to_confirm','confirmed','invalidated','cancelled')),
    revision INTEGER NOT NULL CHECK(revision>0),
    intent_json TEXT NOT NULL CHECK(json_valid(intent_json)),
    config_json TEXT NOT NULL CHECK(json_valid(config_json)),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    confirmed_at_ms INTEGER
);
CREATE INDEX idx_cosim_studies_session ON cosim_studies(session_id, updated_at_ms, id);
CREATE INDEX idx_cosim_studies_status ON cosim_studies(status);

CREATE TABLE cosim_study_revisions (
    study_id INTEGER NOT NULL REFERENCES cosim_studies(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision>0),
    config_json TEXT NOT NULL CHECK(json_valid(config_json)),
    config_sha256 TEXT NOT NULL CHECK(length(config_sha256)=64),
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY(study_id, revision)
);
