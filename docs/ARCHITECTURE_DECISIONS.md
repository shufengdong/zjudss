# 架构决策、踩坑与文档清理记录

本文汇总从 `docs/superpowers/{plans,specs}` 历史实施计划与设计规格中提炼出的长期架构决策、技术选型理由、兼容性约束和踩坑经验。当前可执行合同仍以代码、`backend/resources/agent/v5/manifest.json`、`integration-tests/catalog/features.yaml` 及 `docs/` 下的长期设计文档为准；本文不替代这些真源。

## 1. 权威文档与职责

| 文档 | 职责 |
| --- | --- |
| `docs/architecture.md` | 当前运行架构、边界、一致性/恢复、执行输入与模块归属 |
| `docs/api-design.md` | 当前 HTTP/SSE 公共契约、DTO 与稳定错误码 |
| `docs/db-design.md` | V4 空库 schema、不变量、事务、artifact 引用与血缘 |
| `docs/frontend-design.md` | 前端交互、配置卡、图表工作台与状态恢复 |
| `docs/model-workspace-design.md` | 模型生命周期、案例库、脚本与运行 |
| `docs/agent-prompt-skills-design.md` | Agent bundle、工具权限、skill 门禁、知识检索与结果分析 |
| `docs/integration-testing-design.md` | 测试分层、功能追溯与发布门禁 |
| `docs/v4-deployment.md` | 空库切换、必需配置、资源快照发布与候选发布门禁 |
| `docs/engine-solver-configuration.md` | 引擎算法/路由合同与消费端配置对照 |
| `docs/development-status.md` | 当前实现、硬边界与已验证结果（含历史验收记录） |
| `docs/ARCHITECTURE_DECISIONS.md` | 本文：长期决策、取舍、踩坑与归档记录 |

发生冲突时，优先级为：生产代码/数据库迁移/机器目录与测试 > 当前设计文档 > 本文与历史归档记录。旧计划或规格不得覆盖当前实现。

## 2. 架构决策（ADR）

### ADR-01 V4 空库切换与三类对象分离

- **背景**：V3 中模型、脚本与运行共享旧生命周期，`para` 等参数表与模型表耦合，难以表达独立数据资源、运行冻结输入和血统；同时保留旧协议迁移会扩大双写、双读和兼容测试面。
- **选择**：V4 是空库直接切换版本，不迁移也不兼容 V3 持久化数据；对象明确分为**可变草稿 → 不可变模型版本**、**独立 Data/Struct 数据资源**和**不可变脚本 → 运行/结果数据集/分析派生**。模型表进入草稿，显式发布后冻结版本并自动激活；负荷预测、频谱、计划、`para` 等作为独立数据资源按稳定 ID 管理；脚本创建不运行，运行冻结当时的模型版本、资源、engine contract、Agent bundle/skills 与输入快照。
- **替代方案**：为 V3 持久化做迁移层/双读协议（否决：状态与血缘语义不同，兼容层会长期污染 V4 边界）；把 `para` 继续并入模型版本（否决：数据资源无法独立替换、分析、复用或提升）。
- **理由/约束**：V4 初始迁移建立完整空库 schema，后续只叠加增量迁移；模型/资源/结果正文均为 Snappy Parquet artifact，数据库只保存元数据、hash、schema、状态和血缘；已发布对象不可变，更新通过新版本、新资源或显式 replacement 血缘表达；V4 运行合同与 Agent bundle 版本相互独立（例如 V4 合同配 `v5.2.2` bundle 是正常情况）。模型的规范表示是一组 `{tableName, Snappy Parquet artifact, schema, rowCount, contentHash}`，源文件只是导入介质（普通数据资源保留来源 artifact 以支持重放/替换/审计）；草稿采用 copy-on-reference，读取/写入/查询绑定 `(expectedDraftId, expectedRevision)`，冲突返回 `draft_revision_conflict`，发布在事务内计算按表名排序的规范 content hash、写 publish receipt、清 draft 并自动激活，内容重复复用既有版本，删除后同内容可获得新 ID。
- **来源**：`2026-10-26-independent-data-resources-design.md`、`2026-10-27-v4-independent-data-resources-managed-studies.md`、V2/V3 历史计划与规格（均已归档，原文可从 git 历史恢复）。

### ADR-02 资源身份与命名

- **背景**：同一批上传、DSS 静态拆分、案例投影和列映射都会产生多个分享同一源文件的资源；若用模型表名、文件路径或 alias 推断身份，替换、并发确认和血缘会错乱。
- **选择**：数据资源使用不透明稳定 ID；会话内 `normalized alias` 唯一，alias 仅作展示/引用名称，不作为跨版本身份。资源记录 `schemaRef`/schema/content hash、不可变 normalized/source artifact、`row_count`、来源（`sourceKind`）与 replacement 血缘。Struct 资源替换支持 Replace/SaveAsNew/Cancel，确认时才发布新资源并记录 `replacesResourceId` 与旧 schema/content hash；普通列映射在应用层生成 Snappy Parquet 后经统一上传发布事务创建新资源，不修改源资源。
- **替代方案**：按 alias 覆盖资源或按路径/文件名识别（否决：同 alias 的不同来源血缘不可辨，且会把服务器路径带入公共边界）。
- **理由/约束**：alias 在会话内按规范名唯一，受 catalog 快照语法、保留字、模型表名、结果名、函数名和临时命名空间约束；升级后冲突的资源进入 `needs_rename` 而不自动改名或改写历史 artifact，旧资源可按稳定 ID 继续读取。研究配置与运行可长期冻结资源 ID/alias/schema/content hash；retry/rerun 只跟随显式 `lineage.replacesResourceId`，拒绝仅同 alias 的替换、循环和超过 64 层的链；资源删除/替换使引用它的未确认研究配置失效；已冻结运行/分析继续读快照，不受后续替换或删除影响。
- **来源**：`2026-10-26-independent-data-resources-design.md`、`2026-10-27-v4-independent-data-resources-managed-studies.md` 及多轮数据资源/上传维护性设计。

### ADR-03 引擎快照与 DataFrame 研究门面

- **背景**：引擎目录、案例资源和消费端能力持续演进；若在应用代码硬编码函数/门面/案例数量或把 binary capability 与目录混合，会出现“代码支持但未加载”或“更新目录即静默失效”的漂移。
- **选择**：启动时从 `SPARROWZZ_DIR` 动态读取并校验 `functions.json=2`、`study_facades.json=2`、`dataframes.json=4`、`dtype_grammar=1` 等独立版本 catalog，结合文档与案例按**实际读取字节**计算不可变 snapshot ID，原子发布到 `DATA_DIR/system/engine-resources/<snapshotId>`；运行时只读该发布树。门面输入/结果/选择约束由 `study_facades.json` 及其传递 DataFrame schema 驱动，单个坏门面/坏案例只产生稳定诊断并禁用它，不阻断全局；全局限制/损坏/源树在扫描与发布间变化则启动失败关闭。二进制 capability probe 与资源 snapshot 校验是两个独立门禁，loader 不消费虚假的 binary feature 集合。
- **替代方案**：把门面/案例清单写死在 Rust/前端（否决：无法随资源快照动态发现）；由 binary feature 裁剪 catalog（否决：运行实际能力与资源合同分离）；启动时直接读 `SPARROWZZ_DIR` 后续路径（否决：运行期源树变化会造成身份漂移）。
- **理由/约束**：资源树 update 后必须重启发布新 snapshot；单独替换 `TENSOREVAL_BIN` 不需要重启，下次调用使用当前普通文件；已启动运行/配置固定其 snapshot，历史不热更新；案例扫描只接受 `dss/rssbundle` 下直接含 `manifest.json` 的 `.rssbundle`，manifest schema v2 单研究与 v3 有序多阶段按当前合同解析并逐字段匹配启用的 projection profile；案例数量随 snapshot 动态发现，不是固定接收门槛。投影目录严格按默认匹配，仅对显式声明的旧动态入口保留 30 输入/16 结果前缀；`profileAliases` 只允许 `base` + `contract=current_facade` + 精确尾部 `projectorOutputExtensions`，无效 base/循环按 profile 隔离，ID 覆盖/空 ID/坏别名表使整个目录失败，扩展、输出身份与有序映射不得被绕过。资源树限制为 512 篇 Markdown、单篇 4 MiB、文档合计 64 MiB、2,048 个案例、每案例 10,000 文件/2 GiB、依赖深度 64，超限 `engine_resource_limit_exceeded`；`Engine contract = tensoreval-parquet-v3` 标识应用/adapter 协议而非 eig-rs 版本，`facadeContractHash` 只覆盖输入/结果/传递 schema/dtype 等可执行合同（不覆盖展示文本），用于 `configuration_stale`/`study_contract_changed`。
- **来源**：`2026-10-27-v4-independent-data-resources-managed-studies.md`、`2026-10-24-dynamic-eig-rs-resources-design.md`、`2026-10-30-case-projection-integration.md`、`2026-10-30-all-case-projection-verification-design.md`、`2026-11-06-dynamic-v13-projection-contract-design.md`、`2026-12-02-projection-contract-compatibility.md`。

### ADR-04 引擎进程边界：统一 adapter、无固定超时、可取消与有界取证

- **背景**：tensoreval 可能执行长时间真实研究；固定墙钟超时会误杀合法计算；直接继承管道/收集全部 stderr 会阻塞或耗尽内存；取消若只 drop future 会留下子进程和暂存目录。
- **选择**：所有 `tensoreval` 调用只能经 `backend/src/adapters/`，使用结构化 spec/参数数组与私有输入树，禁止 handler/tool/application 拼命令或启动子进程。生产调用不设固定墙钟超时（测试保留看门狗），持续排空 stdout/stderr，按 `ENGINE_PROCESS_OUTPUT_MAX_BYTES` 保留等额首尾并记录完整字节数/hash；结果只认 Snappy Parquet，运行中与退出后统一检查结果数量、单文件/总量（默认 2 GiB/次、8 GiB/总）、普通文件和路径边界；取消/会话删除/服务关闭通过 future drop 终止整个进程组并清理未发布目录；临时 RSS/wrapper 用 RAII 文件对象管理。
- **替代方案**：固定超时（否决：长研究合法超过任意阈值，且超时无法区分挂死/慢算）；截断输出丢弃证据（否决：无法审计且可能泄漏隐藏路径）；把失败执行的半成品结果发布（否决：破坏不可变与结果原子性）；向用户提供通用导入取消入口（否决：导入/投影/分析没有用户取消合同，只受实际失败、安全拒绝或服务停止约束）。
- **理由/约束**：真实失败、结果监控/安全拒绝或 future 取消都会终止整个进程组；受限 stderr 经脱敏/去路径后最多 64 KiB 发送给模型，完整原始 stderr 只作审计 artifact；engine output hash/字节数保留但路径、命令、secret 不进入报告或公共 API；非零退出、合同拒绝与监控失败分类决定是否可 repair。删除生产超时的同时删除 `TENSOREVAL_TIMEOUT_MS` 及其 spec 参数，旧环境变量存在时忽略而非阻止启动；普通运行新增 `POST /api/runs/{id}/cancel`，不扩展 `status` 枚举，而写 `status=failed` + `stage/error.code=cancelled_by_user`（API/前端显示为中性“已取消”），取消与成功发布用 compare-and-set 竞争终态；带 `managedWorkflowId` 的 run 取消返回 409 `managed_run_cancel_via_workflow`，由 workflow 取消入口统一处理；排队取消不启动引擎并释放名额，活跃取消 drop future 终止进程组，重复取消幂等，跨用户/不存在统一 404。
- **来源**：`2026-10-27-v4-independent-data-resources-managed-studies.md`、`2026-11-04-engine-adapter-resource-maintainability-design.md`、`2026-11-10-unbounded-engine-execution-design.md`、`2026-11-12-large-result-streaming-design.md`。

### ADR-05 统一上传批次、用途确认与案例整体切换

- **背景**：单文件/目录/ZIP/CSV/Excel/Parquet/案例都需要分类、解析、预览、配额预留和显式确认；若在解析阶段直接写模型/资源，失败重试或并发确认会产生部分状态。
- **选择**：所有上传先建立 durable `upload_batches`，保存解析状态、候选、sheet、诊断、解析设置和配额 reservation；解析只生成候选，候选用途仅 `model_table|data_resource|skip`。普通上传确认采用**模型子事务与资源子事务独立提交**，允许部分成功并显式返回 `modelStatus/resourceStatus` 与 receipt，重试只处理失败侧且已成功侧的决定/receipt 冻结；`sourceKind=case` 的“确认切换案例”采用**单事务整体切换**模型、创建/复用并激活版本、发布配套 Data/Struct、退出旧案例资源及其 replacement 后代并使未确认配置失效。候选写入、输入冻结标记与确认执行锁在同一事务完成；确认幂等键 `clientOperationId` 与规范请求 hash 持久化，同操作同 payload 重放返回既有 receipt，同操作不同 payload 返回 `idempotency_conflict`。
- **替代方案**：所有上传统一单事务（否决：普通上传模型/资源需要部分成功可恢复）；所有上传都部分提交（否决：案例必须整体切换，不能留下旧模型+半套新资源）。
- **理由/约束**：DSS 静态导入拆为 20 模型表 + 普通 `para` 资源，但其他门面模型表数量不固定；隐藏 sheet 默认不选；暂存默认保留 24 小时，配额按 `used_bytes+reserved_bytes` 原子检查；失败/放弃/到期幂等释放未消费 staging；确认执行锁阻止候选修改/DELETE/到期清理与提交竞争；重试不得把已完成侧候选从 Skip 改为已发布；案例确认不生成脚本或启动仿真。
- **来源**：`2026-10-26-independent-data-resources-design.md`、`2026-11-01-case-switch-design.md`、`2026-11-04-upload-model-resource-maintainability-design.md`、`2026-11-05-api-frontend-state-integration-design.md`。

### ADR-06 研究配置卡：revision、快照冻结与用户确认权

- **背景**：自然语言研究需要把门面选择、模型输入、Data 绑定、Struct 参数和结果集合完整收敛后才能执行；若 Agent 可以自行确认、任意改字段或用滞后卡覆盖新卡，会产生不可审计执行。
- **选择**：Agent 通过 `search_study_facades`/`prepare_study`/`update_study_results` 只修改当前会话的 revisioned 研究配置卡；配置状态为 `choosing_facade|collecting_inputs|ready_to_confirm|confirmed|invalidated|cancelled`，每次写入提交 `expectedRevision`，只有固定按钮 `POST /api/study-configurations/{id}/confirm` 能最终确认并原子创建受管 workflow 与 provisional run。输入完全由当前 snapshot 门面动态展开：模型只绑定 active 实际表，Data/Struct 只绑定普通资源；唯一兼容资源自动绑定，存在多个候选必须用户选择；同门面历史 Struct 仅作复用建议；列映射生成带血缘的新普通资源；Struct 用户字段与结果 selector 写入工作流私有 Snappy Parquet overlay，不修改或发布长期资源。`ignoredParameters`（如固定门面的 `para.algorithm`）由 catalog 声明并隐藏/恢复基线，不由函数名硬编码；结果选择支持固定/最小/条件约束及 `ordered_stage_selection`（阶段 ID `<index>.<publicName>`，RSS 绑定使用合法 `stage_<index>_<publicName>`）。
- **替代方案**：Agent 直接确认/生成/运行（否决：越过用户确认和并发保护）；把 Struct 覆盖写回资源或把模板当长期资源修改（否决：破坏资源不可变和血缘）；把固定门面的 ignored 字段规则硬编码到前端（否决：目录是唯一权威）。
- **理由/约束**：`prepare_study` 要求先成功 `inspect_workspace` 并给出 1..=4000 Unicode 字符的模型说明；配置卡只在 `confirmed` 后发布脚本与运行；资源替换/删除会使未确认配置 `invalidated`；重放相同配置/操作 ID 幂等；`configuration_stale` 必须重新读取权威卡，不能用历史消息里的旧 payload 恢复。`study_configurations` 是配置状态的唯一权威：确认事务成功后必须以同一 configuration ID 原位更新同一条 `study-config` 消息并发布终态事件；消息发布失败不得回滚或重复创建 workflow/run，后续查询/历史注入只认数据库中仍可编辑的最新配置，不把消息 payload 当成当前状态。Struct 私有快照同时保存 `source`、`userOverrides`、`selectorOverrides` 与合并的 `effective`（含 `values/overrides`），重试/重跑按显式 replacement 后代重放并保留旧读取器兼容字段；`explanation` 先于配置卡持久化，工具收尾失败不得用通用错误覆盖已经持久化的说明/配置卡。
- **来源**：`2026-10-26-independent-data-resources-design.md`、`2026-11-02-study-result-selection-design.md`、`2026-11-03-managed-study-ai-explanation-design.md`、`2026-11-03-run-private-struct-parameter-overrides-design.md`、`2026-11-03-run-private-result-selector-overlay-design.md`、`2026-11-07-study-configuration-terminal-state-design.md`、`2026-11-06-dynamic-v13-projection-contract-design.md`、`2026-12-02-projection-contract-compatibility.md`。

### ADR-07 受管工作流：独立 ScriptAuthor、失败分析、修正预算与精确结果合同

- **背景**：把脚本生成/修复塞给对话 Agent 会扩大授权面并污染对话状态；失败后无限重试或把错误格式结果发布为成功会破坏不可变结果与用户信任。
- **选择**：受管 workflow 由确认事务创建，脚本生成/修复由无工具 `ScriptAuthor` 独立完成；generation 与 repair 都接收冻结配置/输入合同、按需从 snapshot 有界选取的引擎文档（RSS 顶层声明和多结果语法优先）、当前完整脚本、脱敏且最多 64 KiB 的 stderr/诊断。最多 3 次 repair（共最多 4 次引擎调用），父脚本 hash 相同的 repair 仍记录 attempt 并消耗预算但不重复调用引擎；非零退出、结果合同/结构错误可修正，监控/路径/配额/基础设施错误立即失败。失败分析由独立 `FailureAnalyzer` best-effort 调用（30 秒上限），失败只标 `unavailable`，不隐藏日志、不阻断 repair、不改写终态。成功要求结果名称集合、顺序、列名/顺序、逻辑类型族（string/view、list 变体）、非空列实际值、可选 unit 元数据完全满足冻结结果合同且为可读 Snappy Parquet；全部验证通过后在同一数据库事务发布结果、脚本、消息锚点和 workflow 终态。
- **替代方案**：让对话 Agent 生成并自动执行脚本（否决：授权面与工具权限不可控）；无界自动修复或把失败前缀当成成功结果（否决：资源浪费、部分发布与不可审计）；用物理 Arrow nullable 或固定行数代替逻辑结果合同（否决：误拒合法结果或放过缺失值）。
- **理由/约束**：workflow 每会话至多一个非终态；不续跑临时文件，服务重启将非终态收敛为 `service_restarted`；已有候选在正常完成/取消/重启终态时仍原子发布为稳定 script/message 锚点；结果发布失败/取消不留下部分数据集；日志出网前脱敏，原始有界 stderr 仅作审计 artifact。普通运行与受管 workflow 共用独立 `FailureAnalyzer`/失败面板：先脱敏有界 stderr（每流 64 KiB，保留 total/sent/truncated），再把 `analysisStatus=pending` 随失败信封原子落库并发布 durable 失败进度，最后 best-effort 调模型分析（30 秒上限）；`RunRepo` 仅允许当前用户、未删除、已失败且 pending 的记录单向更新为 `complete|unavailable`，分析失败/重启均归一为 `unavailable` 且保留基础日志；证据引用必须逐字存在于脱敏 stderr，stdout 不能冒充 `stderr:` 证据；旧 `engineOutput` 记录映射兼容但不回填分析。
- **来源**：`2026-10-27-v4-independent-data-resources-managed-studies.md`、`2026-11-01-workflow-failure-diagnosis-design.md`、`2026-11-01-run-progress-failure-diagnosis-design.md`、`2026-11-05-study-workflow-run-maintainability-design.md`、`2026-11-06-managed-script-rss-syntax-design.md`。

### ADR-08 不可变 artifact、CAS、引用计数与 tombstone 删除

- **背景**：模型版本、脚本、运行输入、结果、分析输入、图表 Plot Data 共享同一内容寻址存储；若引用计数、发布锁或删除时序不一致，会出现并发 GC 删掉正在读取的文件、删除来源破坏派生血缘或 orphan 堆积。
- **选择**：`artifact.rs` 的 `commit_draft_in_transaction` 是唯一 CAS commit/配额/加锁/幂等内核：在 immediate transaction 内解析用户 storage scope、按 hash 去重、原子 rename 发布 blob、创建 artifact/link 并结算 `used_artifacts/used_bytes`；`artifact_refs.rs` 是已有 link retain/release 的唯一写入边界，按 artifact ID 聚合重复逻辑引用并用 checked arithmetic 更新 `ref_count`，只有首次 link/最后 link 影响 usage。读取经 ArtifactService 的读门闩与所有权校验串行化开启句柄，发布/GC 持写锁；GC 启动/运行期同时扫描 CAS 对象目录回收崩溃遗留且数据库不存在的 blob。删除使用短期 impact token（token hash + 影响 hash + 过期时间），确认时重新计算影响并只允许一次；会话删除先 `deleting` 隐藏并取消任务，再按预览幂等清理，完成后保留最小 `deleted` tombstone；终态运行删除在同一事务 tombstone 运行及全部直接结果，单个结果删除在无 busy consumer 时 tombstone 并释放引用，来源删除后派生/视图通过冻结血缘仍可读。
- **替代方案**：直接删除 artifact 行/文件（否决：破坏历史与派生读取、并发竞争）；按 artifact ID 简单计数而不是按 logical references（否决：重复引用下溢/泄漏）；异步无锁 GC（否决：与发布/删除竞争导致误删）。
- **理由/约束**：已发布 artifact/记录不可修改；零引用 blob 只由 GC 清理；旧成功 cosim 结果首次受控迁入 CAS 与普通数据集共享一份引用，迁移 10/11 只修复索引/清理已删残留，不重复 retain/release；共享历史目录删除前全局检查其他存活持有者，只有最后持有者回收；artifact 外键 nullable 并随 tombstone 清理，避免阻塞 GC。删除结果/运行/会话时关联审计行在同一事务清空 `artifact_id` 并写 `deleted_at_ms`，但保留 `sha256`/血缘身份，确保 GC 不被残留外键阻塞；失败/取消的执行若已取得 CAS 引用但未归属终态，必须释放本轮的引用与 blob。staging 必须位于 `DATA_DIR` 内以支持原子 rename，流式 SHA-256 + fsync 后数据库保存相对路径；同用户同 hash 只计一次 artifact/字节，不同用户分别计；上传暂存用 `storage_scopes.reserved_bytes` 原子预留，避免大量未确认批次绕过配额。
- **来源**：`2026-10-26-independent-data-resources-design.md`、`2026-11-04-artifact-repository-maintainability-design.md`、`2026-11-05-study-workflow-run-maintainability-design.md`、`2026-12-02-v5-review-fixes.md`、`2026-12-02-projection-contract-compatibility.md`。

### ADR-09 结果读取、分析、比较与图表所有权

- **背景**：结果表格分页/下载、自然语言分析、运行比较和图表读取若各自解析 dataset 用户/会话/artifact，会产生权限或内容 hash 不一致；图表若让浏览器/LLM 提交任意 ECharts option，则无法验证、冻结或安全回放。
- **选择**：`ResultSourceService` 是 live dataset 的唯一应用层来源事实（用户、会话、live 状态、artifact scope、schema、content hash、读取源），表格/下载/分析/图表复用；`ParquetDataFrameReader` 独占受控 Parquet 分页、列投影、批次扫描、cursor 内容绑定与 Arrow→JSON 解码。分析输入一次解析同时冻结输入快照与 staging，输出模块验证/提交/清理；比较从来源事实推导稳定键与同名列 dtype/unit 兼容性，再由受控 RSS 生成并复用分析链路，支持 run-pair 与 dataset-pair 但拒绝混用/缺失；图表由服务端 `ChartCompiler::compile` 校验六类受控配置（line/bar/scatter/heatmap/boxplot/histogram）并产出 `chart-model-v1`，保存时物化独立 Snappy Parquet Plot Data 与冻结配置/诊断/schema，前端本地 adapter 确定性映射 ECharts option，后端/DTO/持久化不接收任意 option；已保存图表读取不重新访问 live 来源，来源 tombstone 后仍可恢复并使用自己的 Plot Data artifact。
- **替代方案**：各接口自行读 dataset（否决：口径漂移与越权风险）；把图表当另一条 `result_datasets` 或保存任意 ECharts JSON（否决：污染结果合同/不可验证）；前端直接读取 Parquet 或依赖 live 来源重算保存图表（否决：来源删除后不可恢复且泄漏路径）。
- **理由/约束**：cursor 绑定资源种类、ID/content hash/revision，禁止把变化前后的行合并；模型表/结果/资源共用读取内核但保留各自 DTO、权限与生命周期；预览不写库、保存幂等且名称冲突有稳定错误码；分析/比较/视图输出独立 artifact 并保留 producer 血缘快照；对话 Agent 没有图表创建/修改/复制/删除工具。
- **来源**：`2026-10-25-model-dataframe-viewing-design.md`、`2026-11-03-user-configured-chart-workbench-design.md`、`2026-11-05-result-analysis-chart-maintainability-design.md`、`2026-11-12-large-result-streaming-design.md`。

### ADR-10 对话 Agent：工具权限、按需知识与当前结果直接 RSS 分析

- **背景**：单靠 Prompt 约束权限会导致越权修改/发布/执行；常驻整套引擎文档会让上下文膨胀且过时；用户要求基于当前仿真结果做分析时，如果 Agent 只汇报 schema 或只读截断数据，会产生虚假分析或静默漏算。
- **选择**：`backend/resources/agent/v5/manifest.json` 的 `allowedTools` 是工具暴露集合、顺序和权限的唯一权威；启动时校验 system/skill-index 文件 hash、skill `requiredTools`、工具名唯一，并将 manifest 与 Rust 私有静态构造器 catalog 双向核对，缺实现/额外实现/重复实现均阻止启动；`AgentKnowledge` 只加载 manifest 声明的工具并在运行时执行 skill gate 与请求授权门禁。生产 bundle `v5.2.2` 有 36 个工具、6 个按需 skill；对话 Agent 不能 `create_script`、确认导入/案例、激活历史版本、删除版本/结果、直接启动普通仿真或创建图表；`publish_model_version` 需当前 request message 开头明确肯定发布授权且本轮 `inspect_workspace` 的 draft ref 与 `expectedDraft` 完全一致。引擎知识仅启动时从 snapshot 建索引，Agent 先 `search_engine_docs` 再按 section ID 读取片段；结果分析 `read_result_dataset` 最多 100 行/32 列/64 KiB JSON，完整数据条件用 `assert_all`，List 列用严格非空/等长/锁步 `explode`；active 模型与 dataset 混用必须同精确版本，版本切换返回 `active_model_changed`。每轮注入服务端生成的 `currentResultContext`（当前用户/会话最近 20 条运行中最新成功且仍有存活 dataset 的运行，最多 64 KiB、每 dataset 32 列、文本 256 字符、显式裁剪标志，不读行、不暴露路径）；自然语言结果分析工具 `run_result_analysis` 的 `intent` 是独立的 1..=1000 Unicode 字符审计字符串，不参与脚本；每条用户消息最多 4 次分析调用（含预检失败），对话总轮次 12。
- **替代方案**：把工具权限只写在 system prompt（否决：不可强制、易漂移）；常驻引擎文档或把全量结果塞进上下文（否决：容量与安全）；从已有 schema 推断后不执行分析（否决：用户明确要求结果时不可用说明代替执行）；允许任意阈值线/点标记等不存在的图表能力（否决：虚假承诺）。
- **理由/约束**：所有工具只接收稳定资源 ID、受控 spec、expected revision/patch 与文本，不接受路径/URL/SQL/命令/任意图表 option；跨会话资源统一 `not_found`；旧 `v4` bundle 保留历史但不作为当前生产默认；manifest/工具/skill 变更必须同步版本、hash 与测试，不能关闭 hash 校验。
- **来源**：`2026-10-25-study-intent-planning-design.md`、`2026-11-02-managed-study-conversation-order-design.md`、`2026-11-03-managed-study-ai-explanation-design.md`、`2026-11-05-agent-tool-knowledge-maintainability-design.md`、`2026-11-13-current-result-natural-language-analysis-design.md`、`2026-11-13-result-analysis-intent-string-design.md`、`2026-11-14-conversation-agent-direct-rss-analysis-design.md`。

### ADR-11 AOE 策略包、QSTS 绑定与 HELICS 联合仿真

- **背景**：AOE 策略需要作为不可变资源进入 QSTS 第 34 个 `strategy` 输入，同时不能扩大引擎/对话 Agent 对远程源和任意根的权限；HELICS 多网络研究是独立外部进程，但其结果必须进入统一结果工作台、比较和血缘。
- **选择**：AOE 资源使用统一 `psa.aoe.strategy.bundle`、`schema_version=1`、`policy_version=1` 与有序 `control_models`（旧 `models` 字段拒绝）；服务端按 manifest 校验路径安全/哈希/七列 CSV 与 points（`kind|element` 必需等），生成确定性 canonical ZIP 发布为 `resource_kind=aoe_strategy_bundle` 的不可变资源（`row_count=0`，不进普通 Parquet/图表/分析），旧包需重新发布新资源而非原地改写。QSTS 绑定时冻结资源 ID/schema hash/artifact hash；确认要求显式 `TIME|STATIC|EVENT`（`OFF`/缺省拒绝），按当前 catalog 条件允许策略与 `fault`/`execution_trace` 组合，侧车 `summary/step/audit` 仅在绑定后可选，`source` 独立；执行输入树把 canonical ZIP 解包到 `strategies/<alias>/` 并生成单行 `strategy.parquet`，结果按冻结结果合同名称匹配并发布独立 dataset；引擎 `aoe_strategy_*` 错误为稳定不可修复错误，不进入 repair。HELICS 使用独立 `psa-helics-parquet-v1` 合同、`PSA_HELICS_BIN` 与独立 `cosim_studies/cosim_runs` 生命周期，启动预检 `capabilities --json`、`cosim contract --json` 及 one-MG 代表 project/validate/run；资源冻结到 `DATA_DIR/helics-resources/<snapshotId>/source/dss/{helics,docs}`；成功结果与普通 `result_datasets` 同事务发布（`cosim_run_id` producer），比较支持 dataset-pair，删除支持单结果与终态运行影响预览/tombstone。
- **替代方案**：产品接受远程策略 URL/服务器根/多来源/显式根（否决：信任与路径边界超出产品授权）；把 cosim 结果放在独立不可比较的存储（否决：用户需要统一工作台、分析和血缘）；把 HELICS 失败/共享目录清理静默化（否决：历史成功运行与冻结输入会丢失）。
- **理由/约束**：当前四类 HELICS 结果必需（`bus_voltage`、`pcc_exchange`、`coupling_status`、`summary`），`event` 可选择但文档中“至少一类”不能放宽当前二进制合同；真实 compose 版本曾在大写模型母线 ID 处暴露大小写身份物化缺口，发行门禁必须覆盖大写模型；比较前验证双侧复合主键唯一性，并按结果身份合同的三相相别逐项匹配（未知/不唯一/错配失败关闭）；成功/失败/取消终态不可覆盖，迁移 10/11 负责旧审计引用清理与普通数据集回填；配额不足或终态变化整体回滚引用/数据集并删除本轮新 blob。AOE 再次运行必须保留冻结输入类型并走统一 `ExecutionInputStrategy`，验证真实解包文件/策略目录与 `enabled` 表；策略读取/绑定/解绑严格校验当前会话，绑定变化更新 durable 配置卡 revision；策略 ZIP 下载复用浏览器同源保存并展示失败。`study_facades` 严格版本 2（拒绝版本 1），与 AOE 包自身的 `schema_version=1` 独立；条件根只允许 `unless.anyEnabledRow` 等已声明结构，未知字段拒绝；当前产品只绑稳定 ID 的本地 ZIP，多包 UI、远程 URL、显式服务器根和 Rust-only 扩展不因引擎文档更新自动授权。
- **来源**：`2026-12-02-aoe-contract-sync.md`、`2026-12-02-v5-review-fixes.md`、`2026-12-02-projection-contract-compatibility.md` 及此前 AOE/HELICS 相关设计与实现记录（均已归档）。

### ADR-12 固定用户认证与显式用户作用域

- **背景**：旧 V3/V4 开发期代理身份允许调用方传入 scope/principal，不满足真实多用户隔离；固定用户试验模式需要简单部署，但仍必须防止跨用户读取和未授权写入。
- **选择**：启动时从编译期嵌入的 `backend/resources/init_users.csv`（严格 `ID,NAME` 表头）经同一 `seed_users` 路径事务播种固定用户，密码初始等于 ID，Argon2id 每行随机 salt 并只保存 hash；种子 SHA-256 变化或用户表不匹配返回 `user_seed_mismatch_reset_required`，不记录 ID/密码。登录生成至少 32 字节随机 token，只保存 SHA-256 hash，Cookie 固定 `HttpOnly; SameSite=Lax; Path=/`，`SESSION_COOKIE_SECURE` 控制安全属性；除 `/health` 与登录/登出外所有路由（含 SSE）经过 `require_user`，`CurrentUser` 携带 `UserId`、`storage_scope_id` 与 `auth_session_hash`。所有 repository 查询显式接收 `UserId`，通过 session/workspace 关系校验所有权；跨用户与不存在资源统一 404，storage scope 只来自认证 principal。
- **替代方案**：继续信任代理 token/客户端 `AccessScope`（否决：可伪造、边界不清）；在 handler 内零散检查 owner（否决：遗漏和错误码不一致）；使用测试专用认证旁路（否决：掩盖真实登录与隔离回归）。
- **理由/约束**：固定用户初始密码与 ID 相同只适用于已明确接受风险的试用环境，公网必须 HTTPS 反向代理 + `SESSION_COOKIE_SECURE=true`；会话默认 30 天滑动窗口，只在超过半 TTL 后续期且先提交数据库再设置 Cookie；logout 立即撤销 session 并广播终止该 session 的 SSE，SSE 心跳不续期；前端认证状态机按用户 keyed 重置，防止切换用户时闪现上一用户数据；旧 `OWNER_*`、`AUTH_MODE`/`AUTH_PROXY_TOKEN` 环境变量被配置层明确拒绝，不接受历史别名；生产数据迁移/删除作用域都应以 `UserId` 为键。
- **来源**：`2026-10-23-v3-fixed-user-auth-design.md`、`2026-10-27-v4-independent-data-resources-managed-studies.md`、`2026-11-05-global-verification-deployment-docs-design.md`。

### ADR-13 V4 数据库、事务与恢复不变量

- **背景**：多角色并发（上传确认、配置确认、工作流终态、删除/GC、启动恢复）下，如果事务边界或状态迁移不严格，会出现部分发布、旧卡覆盖新卡或孤儿 artifact。
- **选择**：initial migration 建立 V4 空库 schema，后续按顺序应用增量迁移（5 AOE 资源 kind、6 `active_model` 来源 CHECK、7 cosim dataset producer/视图、8 dataset-pair 比较、9 cosim 运行删除、10 审计引用清理、11 旧 cosim 数据集回填）；SQLite 触发器禁止修改已发布版本/DataFrame 内容、阻止 `deleting` 会话绕过 application 写入。操作卡（upload/config/workflow 等）按 `operation_id` 原位递增 revision，写入用 expected revision/状态顺序拒绝陈旧卡覆盖；运行/结果/分析删除用 tombstone + 局部 preview token；`result_datasets` 必须且只能有一个生产者（run/analysis/cosim），`result_dataset_sources` 提供统一来源视图；工作流确认的私有 Struct/selector input 在确认事务中与 workflow/provisional run/进度消息原子提交，重放/竞争失败不提交未消费 staging。
- **替代方案**：把状态机分散到 handler/repository 各自 SQL（否决：事务与约束不可审计）；允许终态改写或物理删除行破坏血缘（否决：历史/审计/引用释放不一致）；不使用触发器（否决：绕过应用层写入会破坏不变量）。
- **理由/约束**：启动顺序固定为配置读取 → 引擎 capability 探测 → 可选 HELICS 预检/资源发布 → Agent bundle 校验 → 引擎资源 load/publish → 迁移/恢复/播种 → 应用状态装配 → 监听 HTTP；`rebuild-search-index` 不启动 HTTP/引擎预检；repository 异步请求在 `spawn_blocking` 内做 Diesel 同步访问；迁移 down/up 与回填有专门回归；应用层幂等检查必须保留数据库内同一幂等检查以关闭竞争窗口。
- **来源**：`2026-10-26-independent-data-resources-design.md`、`2026-10-27-v4-independent-data-resources-managed-studies.md`、`2026-11-04-artifact-repository-maintainability-design.md`、`2026-11-05-study-workflow-run-maintainability-design.md`、`2026-12-02-v5-review-fixes.md`、`2026-12-02-projection-contract-compatibility.md`。

### ADR-14 前端交互、状态恢复与受控图表构建

- **背景**：对话+工作台需要处理长任务、SSE 重连、切换会话/比较请求的迟到响应、删除影响确认与受控图表编辑；若直接信任组件状态或使用浏览器全局状态，刷新/切换/并发会产生旧数据覆盖。
- **选择**：桌面对话/历史/结果三列与窄屏可访问 drawer；Composer 固定按钮仅用于上传/资源/脚本运行/确认/删除等高频明确动作，模型修改/研究/分析/比较走自然语言 Agent 工具链。localStorage 只保存当前用户最后会话 ID，切换用户清空业务状态；SSE 使用 `messageId:revision` 游标和 around window，消息/操作卡按 revision 原位更新，服务端权威状态优先于历史 payload。一次性读取用 request-generation gate 拒绝卸载/切换后的迟到响应；下载/错误解析/取消统一经 `api/client.ts`；资源/图表 cursor 按稳定 ID 覆盖并保留首次顺序，显式刷新使旧请求/分页失效；影响删除使用共享对话框外壳但领域 preview/token/副作用分离，旧 token 被拒后需重新预览确认。图表工作台 `chart_builder/` 分离纯字段/config 转换、capability/preview/save Hook、模板控件与显示控件，浏览器只提交受控 `ChartConfig`，本地按六类 adapter 将 `chart-model-v1` 映射为 ECharts option，不保存/传输任意 option。
- **替代方案**：把领域状态塞进全局 store 或依赖 URL/刷新恢复（否决：状态重复且竞态难控）；组件自行拼下载/错误处理/ECharts option（否决：重复、绕过受控契约）；删除操作直接 `window.confirm`（否决：无影响说明、无 token 保护）。
- **理由/约束**：前端只能获得稳定 ID/受控 DTO 与下载附件，不接触服务器路径、命令、SQL；错误提示/日志受控脱敏；消息按稳定数值 ID 排序，不按类型/时间戳重排；模型说明先于配置卡（服务端补标题/配置 ID/确认提示），长卡折叠为按配置 ID 的 `sessionStorage` 展示偏好，错误/stale 自动展开；可折叠卡只改变展示偏好，不改变服务端配置 revision；浏览器测试走真实 Vite/Axum/SQLite/CAS 路由，mock 仅限外部场景/LLM。
- **来源**：`2026-11-03-user-configured-chart-workbench-design.md`、`2026-11-05-api-frontend-state-integration-design.md`、`2026-11-05-result-analysis-chart-maintainability-design.md`、`2026-11-05-global-verification-deployment-docs-design.md`、`2026-11-10-backend-maintainability-api-docs-design.md`。

### ADR-15 对话 Agent 直接生成 RSS 进行多源结果分析

- **背景**：用户需要对当前结果、active 模型表和本地数据资源做筛选/聚合/List 展开/越限等派生分析，同时不引入第二套脚本生成器或隐藏 LLM 调用；必须防止静默混用模型版本、把样例当全量事实、将完整 Parquet 或物理路径交给模型、以及无限重试。
- **选择**：当前对话 Agent 本身作为唯一脚本作者，经 `read_result_dataset`（最多 100 行/32 列、完整成功 JSON ≤64 KiB）、`read_model_dataframe` 与 `read_data_resource` 按需读取有界元数据/样例，按需查询引擎文档后直接生成 `run_result_analysis.script` 并重提完整脚本；不引入第二个 AnalysisAuthor/ScriptAuthor 或后端隐藏 LLM，也不使用结构化计划 DSL。`inputs` 每个元素必须且只能提供 `modelDataframeId` / `datasetId` / `resourceId` 三类之一，三类合计 1..=20，alias 唯一且不能与保留名/函数名/输出名冲突；ID 在工具边界用十进制整数、HTTP DTO 仍为字符串。active 模型输入校验当前 workspace 唯一 active 版本并冻结 `modelVersionId`、`modelDataframeId`、table name、artifact、schema、content hash 与 alias；active 竞态返回 `active_model_changed`。active 模型与 dataset 混用时，dataset 必须沿不可变 lineage 最多 64 层解析出唯一冻结模型版本且精确等于当前 active 版本 ID；无来源/多来源/循环/超深/不一致统一 `analysis_model_origin_mismatch`，不能用 content hash 相等替代版本 ID，也不提供跨版本确认开关。结构预检 `AnalysisScriptInspector` 仅基于当前 snapshot 的 `functions.json` 校验顶层声明/分号、禁止控制流/直接 alias 赋值/输入重绑定、输出名与 `expectedOutputs` 精确一致、函数存在且 arity 匹配，并禁止 `import_*`、`read*`、`import_df_url`、`ds_*`、投影/IO/研究/网络入口；它不是第二套 RSDss 解释器，列/join/List/null 语义仍以 tensoreval 为准。
- **替代方案**：引入独立 AnalysisAuthor（否决：增加第二套 prompt/模型调用/审计/故障边界，且用户意图与执行脚本分离）；结构化分析计划 + 确定性编译器（否决：形成新 DSL、覆盖不了完整 RSDss、把“生成脚本”变成生成计划）；允许工具省略输入或让模型直接猜（否决：多结果歧义、隐式输入变化、无法审计）；只在 zjudss 重写 Polars 类型推断/传播（否决：形成漂移的第二执行器）。
- **理由/约束**：可修正错误限于 RSDss 解析/arity、未知列、dtype/List 不兼容、join/aggregate 语义与输出名合同；诊断转为稳定 code/阶段与最多 64 KiB 脱敏反馈，路径/命令/secret/原始 stderr 不进入模型或工具消息；路径安全、监控、配额、来源消失、存储/基础设施错误立即停止。每条用户消息最多 4 次分析调用（初次 + 最多 3 次修正，预检失败和实际执行失败都消耗预算），第五次返回 `analysis_repair_budget_exhausted` 且不执行；`MAX_TURNS=12`，到达上限提示“本轮工具调用已达到上限，操作尚未完成”。通过预检但引擎失败的每次尝试都保留独立 failed run 与完整脚本/冻结输入，不被后续成功覆盖；`assert_all` 与严格锁步 `explode` 为 RSDss 通用函数（全量 Boolean 等长、空表 vacuous、false/null 或无部分输出失败），失败属于数据条件，不能删行/填默认值/猜基准自动修复。V4 初始 migration 增加 `engine_resource_snapshot_id` 与来源/血缘列，模型 ID 作为审计值保留；分析详情只读冻结记录，返回实际脚本/hash/snapshot/contract/有序输入摘要，不提供编辑/重跑/路径/下载。
- **来源**：`2026-11-13-current-result-natural-language-analysis-design.md`、`2026-11-13-result-analysis-intent-string-design.md`、`2026-11-14-conversation-agent-direct-rss-analysis-design.md`、`2026-11-15-conversation-agent-direct-rss-analysis.md`。

### ADR-16 测试分层、动态发布门禁与功能追溯

- **背景**：真实引擎/LLM 依赖昂贵且可能外部阻塞；若把历史快照数量、固定案例清单或候选报告当作门禁，会掩盖外部兼容性问题；只做静态注册表枚举也不能证明用户旅程。
- **选择**：Rust/Vitest/Playwright 作为 PR 确定性回归，Scripted LLM/ScenarioEngine 只替换外部模型/引擎行为，仍经真实 HTTP/UI/DB/CAS；Release lane 使用当前 `TENSOREVAL_BIN` 与真实所选 LLM provider（DeepSeek/百炼），从当前 resource snapshot 动态发现全部案例，要求所有可导入案例 projector 本次真实零失败、被引用 profile 各至少一个代表运行成功；候选报告记录本次 binary/SHA/snapshot，不固定案例、门面或 profile 数量，旧报告不能用；真实 LLM 逐案例自然语言长测独立 opt-in（`scripts/test-manual-case-journeys`，隔离 DB/目录、报告脱敏、失败须人工复核，支持聚焦/续跑但不替代全量）。
- **替代方案**：默认 CI 跑真实 LLM/引擎（否决：成本/凭据/外部不稳定）；只检查 manifest 静态结构不真实执行 projector（否决：无法发现外部兼容性与配方错误）；把历史 144/150/193 计数写死为接收门槛（否决：资源树正常增长会误杀或掩盖失败）。
- **理由/约束**：Playwright 必须记录真实成功路由证据，不能用组件单测替代；`features.yaml` 是“100% 功能覆盖”的机器目录，把每个公共合同绑定到真实 Rust/Vitest/Playwright 行为测试，100% 指适用目录项均有自动化业务断言并在指定门禁通过，不是行覆盖；合同 manifest 未接入时 `coveragePercent` 必须为 `null`。功能目录 `features.yaml` 的 `source` 指向当前长期文档的可解析标题，sourceExists 会校验文件和 anchor；发布脚本从 manifest 读取工具/版本，不维护第二份 allowlist/版本镜像；旧报告/失败报告在候选门禁前清除或重建；真实 LLM/HELICS/部署独立验收，未执行的 lane 不计为通过。`add_route!`/`for_each_agent_tool!` 等单一宏同时生成生产实现与 manifest，路由/工具双向核对；E2E 控制接口只在 `e2e-test` feature 编译、仅监听 loopback + token，不合并进生产 router；测试用 barrier/Notify 而非固定 sleep，缺真实依赖环境变量时非零失败，不允许 mark ignored 后成功。
- **来源**：`2026-10-22-v2-integration-testing.md`、`2026-10-30-all-case-projection-verification-design.md`、`2026-10-30-natural-language-publish-manual-case-journey-design.md`、`2026-11-05-global-verification-deployment-docs-design.md`、`2026-11-15-conversation-agent-direct-rss-analysis.md`。

### ADR-17 维护性重构：公共归属单一、按不变量拆分

- **背景**：功能快速演进后重复逻辑（artifact 提交/引用、进程边界、资源加载、上传确认、workflow/run 状态、图表编译）散落；按文件长度或表面相似合并会掩盖不同错误类型/事务语义。
- **选择**：为每个跨用例重复出现的数据形状/事务指定唯一归属（见 `architecture.md` 的维护性归属表）：`AppState::assemble` 组合根；`api/error.rs` 公共错误映射；`api/query.rs` 查询列解析；`events/{mod,writer,bus}` 拆分 wire/card、持久化广播与 session bus；`workflow_result_contract.rs` 托管结果合同；`artifact.rs` CAS 提交 + `artifact_refs.rs` link 计数；adapter process 拆 control/execution/result_scan/monitor/task_file；engine_resources 拆 tree/loader/publisher；上传确认由 `UploadConfirmationService`/`UploadConfirmationRepo` 单一拥有而 `PublicationStrategy` 选择普通双事务或案例整体切换；工作流/运行仓储按所有权拆 confirm/retry/attempt/终态/恢复/删除事务，但保持稳定 facade 和错误类型。大型单文件只在拥有不可再分割合同/编排时保留，不为缩短文件复制合同或改变公开 facade。
- **替代方案**：继续复制 helper/事务片段（否决：引用计数、错误码、事务边界漂移）；把不同语义的图表/错误类型/DB 实体合并为通用框架（否决：统计/边界不同）；为“整洁”重写公共行为而不保留 facade（否决：扩大改动风险）。
- **理由/约束**：维护性重构必须保持 REST/SSE、DTO、稳定错误码、数据库 schema、Agent bundle/权限、引擎边界和功能目录不变；repository 不接受 application DTO，只接收稳定 ID/hash/冻结 JSON/显式 command；错误按边界保留，不合并成含糊全局码；只抽具有独立不变量与测试所有权的职责。
- **来源**：`2026-11-04-maintainability-foundations.md`、`2026-11-04-artifact-repository-maintainability-design.md`、`2026-11-04-engine-adapter-resource-maintainability-design.md`、`2026-11-04-upload-model-resource-maintainability-design.md`、`2026-11-05-study-workflow-run-maintainability-design.md`、`2026-11-05-result-analysis-chart-maintainability-design.md`、`2026-11-05-agent-tool-knowledge-maintainability-design.md`、`2026-11-05-api-frontend-state-integration-design.md`、`2026-11-10-backend-maintainability-api-docs-design.md`。

### ADR-18 引擎能力与消费端同步纪律（含 2026-12-02/12-11 合同修复）

- **背景**：上游 eig-rs/sparrowzz 的算法、投影、动态 V13、AOE manifest、DOC 案例与 HELICS 能力会持续演进；消费端若靠名称猜测、静默回退或只改文档，会在真实 binary/snapshot 上失败。
- **选择**：消费端以启动加载的 snapshot catalog 为唯一产品能力来源；`algorithm`（`normal|current_injection|radial|newton`，算法值去首尾空白并忽略 ASCII 大小写）与 DSS `solver`（`normal|radial|newton`，去 ASCII 大小写但不 trim，缺省保持 omitted）语义分离，固定门面通过 `ignoredParameters` 隐藏算法，冲突由引擎返回 `TENSOREVAL.DSS.EXECUTION.SOLVER_INVALID`；`normal` 结果 `summary.method` 写 `current_injection`。AOE 统一 `control_models`、`schema_version=1`、`study_facades` v2（`unless.anyEnabledRow` 等条件显式建模），旧 `models`/未知字段/cond 版本拒绝；动态 V13 投影按 `profile.resultMap(manifest.projection.results)` 映射为原生结果的非空、唯一、有序子集，未知/重复/重排映射失败关闭；旧快照/旧 artifact/旧冻结输入保持原字节，更新通过新资源/新 snapshot 表达。
- **替代方案**：在前端/Agent 硬编码函数名或字段规则（否决：目录与引擎升级会静默失效）；把未知 catalog 字段/版本降级兼容（否决：可能误解释条件或结果映射）；为通过门禁放宽资源 loader/断言（否决：掩盖真实外部兼容性问题）。
- **理由/约束**：上游资源更新后必须用匹配 binary 重启发布新 snapshot，既有运行保留冻结身份；真实引擎/LLM/HELICS/部署分别验收，不因文档/静态校验通过而宣称运行证据；历史迭代中曾出现 AOE `models`/`control_models` 漂移、V13 原生结果前缀与受管结果映射不一致、HELICS compose 大写母线 ID 失败等，均通过真实 red-green 回归与 catalog 同步修复，后续变更须沿用相同契约测试。
- **来源**：`2026-10-24-dynamic-eig-rs-resources-design.md`、`2026-11-06-dynamic-v13-projection-contract-design.md`、`2026-11-10-unbounded-engine-execution-design.md`、`2026-12-02-aoe-contract-sync.md`、`2026-12-02-projection-contract-compatibility.md`、`2026-12-02-v5-review-fixes.md`。

**2026-12-30 引擎资源目录升级补充**

- **选择**：继续消费现有 `tensoreval-parquet-v3` 和现有 catalog schema 版本。新增 Struct 字段、动态结果及案例 profile 由实际目录及 schema hash 描述。冻结旧资源身份保留，启动重载当前目录。
- **选择**：HELICS 上游的 `examples.json` 登记原生研究入口与开发支持资源，`catalog.json` 登记可供本项目使用的应用案例。加载和发布共同核验共享根中的登记路径，逐个验证并冻结应用案例完整文件闭包；原生示例的变化不影响应用快照身份。新原生 CLI 名称为 `tensoreval-helics`，配置变量沿用 `PSA_HELICS_BIN`。
- **监控约束**：新版 HELICS 原生运行会删除握手文件及原子改名报告暂存项，运行中报告扫描只容忍子项 `NotFound` 竞态。报告根及最终扫描仍严格验证，软链接、特殊文件、大小/数量超限继续拒绝。
- **理由**：上游新增主配、分层、RMS 与 HIL 能力各有独立执行合同。由已验证的机器目录和已注册工具决定应用可执行范围，避免把原生案例入口或说明文档当作受管门面、资源 ID 或执行授权。

## 3. 踩坑与不变量

1. **发布授权不能只靠 Prompt**：`publish_model_version` 必须同时满足当前 request message 开头明确肯定发布授权与本轮 `inspect_workspace` 的 draft ref 相等；否定、问句、引用或解释性请求都不构成授权，绝不能因为 Agent “认为应发布”而发布。
2. **可变配置卡必须带 revision**：所有研究配置写操作提交 `expectedRevision`，数据库/服务端拒绝陈旧卡；历史消息中的旧 payload 不能恢复已确认/失效/取消配置；`update_study_results` 只改当前未确认卡的 result 选择，不确认、不生成脚本。
3. **Struct 参数与资源是两个层次**：`userOverrides.field=null` 表示删除覆盖，与 nullable null 不同；私有 overlay 按冻结有效值编码，省略可选字段不能偷偷回填默认值；Parquet 不能表示“一行零列”，只在合同允许零行时编码零行零列，否则拒绝。
4. **物理 Arrow 类型不等于逻辑结果合同**：逻辑字符串接受 `Utf8/LargeUtf8/Utf8View`，list/matrix 接受 `List/LargeList/ListView/LargeListView` 且元素类型匹配；箭头 nullable 标志不能代替对非空合同实际 null 的扫描；unit 缺失允许（引擎未写时），存在且冲突必须拒绝；零行合法。
5. **上传确认的持久幂等与执行锁分离**：同操作同 payload 重放返回既有 receipt（即使过期时间已过），同操作不同 payload 返回 `idempotency_conflict`；执行中候选修改/DELETE 冲突，过期清理延后；确认输入冻结标记与锁在同一事务，启动恢复只补完已持久化两个子事务状态的 `confirmation_started` 批次。
6. **普通上传与案例切换不能使用同一提交策略**：普通上传模型/资源两个独立子事务允许 `partially_confirmed` 并只重试失败侧；案例整体切换必须单事务，失败则原模型和资源不变、已选案例决定不可改为 Skip/另一用途。
7. **引擎执行没有固定超时，但取消必须杀进程组**：不能用短超时掩盖长任务；取消/会话删除/丢弃 future 时不能只 drop，必须终止整个进程组并清理未发布目录；stdout/stderr 必须持续 drain，不能阻塞管道；发送给模型的 stderr 脱敏到 64 KiB，完整原文只作审计 artifact。
8. **结果扫描只在退出后做最终一致扫描**：监控不能维护第二套规则；部分结果、路径逃逸、软链接/特殊文件、超限结果不得截断或发布；运行中与退出后检查同一结果合同；失败/取消释放未发布 artifact。
9. **资源快照身份来自实际读取字节**：`SPARROWZZ_DIR` 扫描与发布间文件变化必须 `engine_resource_changed_during_scan`；单个坏案例保留不可导入叶节点与脱敏诊断，不阻断其他案例；全局资源限制/目录逃逸则启动失败；发布树不可变且运行期不热更新。
10. **binary 与资源 snapshot 独立**：启动功能性探测 TENSOREVAL_BIN 的命名 Parquet/import 能力，再从 SPARROWZZ_DIR 加载 catalog；loader 不依据 binary feature 裁剪资源；单独替换二进制不重启生效，资源/文档变更必须重启发布新 snapshot。
11. **AOE 包格式只认统一 schema**：`control_models` 有序数组、`schema_version=1`、`policy_version=1`；旧 `models`/混用/未知字段/URI/路径越界/哈希不符/非 command delay（含 0）拒绝；工具参数和资源摘要的 `models` 是模型列表语义，不要与服务端生成文件目录 `aoes/`/manifest 字段混淆；旧包只能重新发布新资源。
12. **AOE 与 HELICS 侧车按使用条件启用**：`strategy_summary/step/audit` 仅有绑定策略时可选择，`source` 独立可选且无策略时发布有类型空表；`fault`/`execution_trace` 组合按 catalog `unless.anyEnabledRow` 区分原生拒绝与策略启用；`aoe_strategy_*` 错误不可修复，不能进入 ScriptAuthor 修正循环；AOE 再次运行/重试必须保留策略资源类型并验证真实解包目录/输入表，策略工具只能访问当前会话的策略资源，绑定/解绑后必须发布含新 revision 的配置卡。
13. **HELICS 模板文档与真实二进制合同不能混用**：文档声明 capabilities 是子集，实际发布二进制仍须通过 `capabilities --json` 的 qsts/native_helics/parquet 与角色预检；当前四类结果必需，不能把空表当实现；compose 大写模型母线 ID 曾失败，发行验证需包含；共享历史目录清理前检查其他存活持有者。
14. **删除必须用影响预览与 tombstone**：会话先隐藏再取消任务、按预览 token 幂等清理；非终态运行或存在 busy consumer 的结果不能删除；终态运行与所有直接结果同一事务 tombstone；结果/图表来源删除后已派生/物化对象靠冻结 schema/hash/血缘仍可读，不能回查 live 来源。
15. **artifact 引用按逻辑引用计数**：一个上传文件拆多资源共享 source artifact 但逐逻辑引用 retain/release；`artifact_refs.rs` 聚合重复 ID 并用 checked arithmetic；只有 link 首次创建/最后删除才改变 usage；CAS blob 发布/读取/GC 受读写锁保护；崩溃遗留对象由扫描回收，不猜测 DB 外引用。
16. **图表不能成为任意 ECharts 逃逸**：服务端只接受受控 `ChartConfig` 并编译 `chart-model-v1`；预览不写库；保存物化独立 Plot Data 并冻结来源快照，来源删除仍可恢复；前端只在本地确定性映射 option，不把 option 传回服务器；Agent 不拥有图表工具。
17. **当前结果分析要实际执行，不用说明代替**：用户要求读取 schema 后分析时，Agent 必须继续调用 `run_result_analysis`；完整数据依赖先用 `assert_all`，List 列用严格 `explode`；截断 `read_result_dataset` 不能当唯一匹配；active 模型变化返回 `active_model_changed`；`intent` 独立于脚本且 1..=1000 字符，空白/超限不创建记录；第五次分析调用返回 `analysis_repair_budget_exhausted`。
18. **工具/skill 权限有唯一清单**：manifest `allowedTools` 决定暴露与顺序，Rust catalog 只保存构造器，启动双向核对；skill `requiredTools` 运行时强制；版本/skill hash/文件 hash 全量验证，注释/文案改动也必须重算；不能关闭校验恢复启动。
19. **前后端异步状态要防迟到覆盖**：request-generation gate 拒绝卸载/切换后的旧响应；同会话资源/图表 cursor 按稳定 ID 覆盖并保留首次顺序，显式刷新使旧请求/分页失效；SSE 先持久化再广播，`messageId:revision` 游标与 around window 保持历史锚定；本地存储只记每用户最后会话 ID。
20. **动态测试/报告不写死历史数量**：资源目录随 snapshot 动态发现，报告中的案例/门面/profile 数、binary hash、snapshot 是本次证据而非接收门槛；历史 144/150/193/208/214 等只说明当时快照；任何报错/失败类别不得通过 skip/删除案例/放宽断言绕过。
21. **迁移与 schema 合同必须成对维护**：新增迁移需提供 up/down 与回填/清理验证；SQLite 重建表（cosim dataset/比较）要保留旧行、触发器和外键语义；`active_model` 等来源 CHECK 扩展需同步重建受影响表；database trigger 是最后一道防线，不能绕过应用层直接写状态。
22. **模型/资源读取与删除不能竞态**：读取在 ArtifactService 读门闩内校验所有权并打开句柄，release/GC 用写门闩，避免校验后被并发删除；草稿 cursor 绑定 draftId/revision/contentHash，版本表只依赖稳定 DataFrame ID；跨用户与不存在统一 404。
23. **搜索与日志脱敏边界**：搜索只索引会话标题、摘要、脚本/运行摘要，不索引脚本全文、原始 stderr、私有路径；消息命中保留稳定 message ID，通过 around window 在存活会话中读取；FTS 损坏返回 503 不影响普通读取；出网日志再次脱敏，不返回命令/路径/hash/secret。
24. **旧 AOE/文档路径与计数不能当现行契约**：旧计划/规格中的步骤、旧 `models` 字段、旧三值算法枚举、旧 catalog 条件、旧 case 计数均为历史；当前以代码、机器目录、`docs/` 长期文档和真实报告为准；原计划/规格已归档清理，原文可从 git 历史恢复。

## 4. 已归档文档与清理记录

2026-12-15 按本仓库 `AGENTS.md` 新增的“计划完成后的文档提炼与清理”规则，完成历史计划与设计规格的提炼清理：

- **归档范围**：`docs/superpowers/plans/` 49 篇实施计划 + `docs/superpowers/specs/` 42 篇设计规格（共 91 篇，均为已跟踪文件）逐篇阅读并提炼；删除整个 `docs/superpowers/` 目录。原文可从 git 历史按原文件名恢复。
- **被忽略过程台账**：`.superpowers/sdd/` 下 V3 过程台账（2 组 progress/plan-path/task brief，共 6 个文件）为未跟踪过程文件；已确认其历史内容已被 V4 空库架构、安全用户隔离和本文 ADR-01/12/13 覆盖，并先备份到 `/tmp/zjudss-superpowers-sdd-backup-20261215.tar.gz`，随后删除该忽略目录。
- **提炼去向**：长期决策与踩坑集中到本文；当前架构/接口/数据库/前端/Agent/部署/引擎/测试细节继续以 `docs/` 各长期设计文档为准；已同步更新 `AGENTS.md`、`README.md`、`docs/architecture.md`、`docs/api-design.md`、`docs/db-design.md`、`docs/frontend-design.md`、`docs/development-status.md` 和 `integration-tests/catalog/features.yaml` 的旧计划/规格引用与 source anchor。
- **历史文档分组索引**（原文件均在 git 历史中可检索）：
  - V2/V3 阶段（`2026-10-22-v2-*`、`2026-10-23-v3-*`、`2026-10-24-*`、`2026-10-25-*`、`2026-10-26-*`）：V2 仿真工作区/集成测试、V3 模型/脚本/运行/固定用户认证/依赖刷新/动态资源/案例库/模型查看/运行详情/意图规划/工作区折叠等，历史协议已被 V4 取代。
  - V4 核心与上传/研究配置（`2026-10-27-v4-*` 至 `2026-11-03-*`）：V4 独立数据资源与受管研究、百炼 provider、案例导入卡归位、全案例投影验证、案例整体切换、失败诊断、结果选择、解释折叠、私有 selector/Struct 覆盖、图表工作台。
  - 维护性重构（`2026-11-04-*` 至 `2026-11-10-*`）：artifact/数据库/仓储、引擎 adapter/资源目录、上传/模型/资源、Agent/工具/知识、API/前端状态、结果分析/图表、研究配置/工作流/运行、全局验证/部署/文档、后端 API 文档维护性设计。
  - 后续合同演进（`2026-11-06-*` 至 `2026-12-02-*`）：Dynamic V13 投影合同、受管脚本 RSS 语法、配置终态同步、无固定超时引擎执行、大结果流式下载、当前结果自然语言分析、intent 字符串、对话 Agent 直接 RSS 分析、AOE 合同同步、动态投影合同兼容、V5 审查修复。
- **第二轮（2026-12-15）**：合并 2026-12 日期增量/验收段，消除 `README.md`、`docs/development-status.md`、`docs/engine-solver-configuration.md`、`docs/v4-deployment.md`、`docs/integration-testing-design.md`、`docs/v4-tester-guide.md` 之间重复的 DOC 1_1/1_2/2_1/2_2、RunVplot/SeasonTarget、214 案例与 AOE 修复记录，保留当前合同、停止边界和上游证据索引；`development-status.md` 从 900 行精简为当前状态/合同/边界/验证基线（原日期验证日志从 git 历史恢复）；`docs/v4-tester-guide.md` 移除历史 150 案例分组/路径清单并保留 9 个 `CASE_JOURNEY_PROMPT` 提示词块，`docs/engine-solver-configuration.md`、`docs/v4-deployment.md`、`docs/integration-testing-design.md` 压缩为当前案例/停止边界与发布验证摘要；所有指向旧日期 anchor 的链接改指 `development-status.md#当前验证基线`。`integration-testing-design.md#coverage-matrix` 等被测试/功能目录引用的 anchor 保持原样；同步删除并备份被忽略的 `.superpowers/sdd` V3 台账。
- **维护规则**：后续新增重要设计优先更新 `docs/` 现有长期文档与本文；确需新增计划时使用 `docs/superpowers/plans/` 等临时路径，任务完成后按 `AGENTS.md` 规则提炼并清理，不将一次性执行步骤留作长期契约。更新文档索引/功能目录引用时需验证 `check-functional-coverage` 的 `source` 文件与 heading anchor 可解析，且不运行全局格式化。
