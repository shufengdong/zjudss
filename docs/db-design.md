# V4 数据库设计

> 当前 initial migration 已切换为 V4 空库 schema，不迁移或兼容 V3 数据。数据资源、运行输入绑定、可空
> run→script message 锚点、运行/直接结果 tombstone 删除的完整产品要求见
> [`2026-10-26-independent-data-resources-design.md`](superpowers/specs/2026-10-26-independent-data-resources-design.md)；
> 不为 V3 数据库设计迁移或兼容层。

`engine_resource_snapshots` 保存四个独立 catalog 版本、组合 catalog hash、诊断/门面数量摘要和 `is_current`。
启动发布在同一事务中清除旧 current 标记并写入当前 snapshot；partial unique index 保证全库最多一个 current。
旧 snapshot 行不会在发布新 snapshot 时删除，脚本、工作流和运行的外键继续阻止仍有历史引用的 snapshot 被回收。

## Scope

SQLite 的V4基线由 `backend/migrations/00000000000000_initial` 从空库建立，随后按顺序应用尚未执行的增量迁移；
`db::run_migrations` 使用嵌入的完整迁移集合，不只执行initial。已有兼容V4库应用待执行迁移；V3或不兼容开发schema
不提供迁移兼容层。实体、索引和触发器以initial及后续迁移共同为准，`db/schema.rs` 是Diesel的查询声明。
模型和结果正文保存在按用户storage scope引用的内容寻址artifact；数据库保存所有权、状态、hash、schema、快照和血缘。

## Entity groups

- 身份：`users`、`auth_sessions`、`storage_scopes`、`artifacts`、`storage_scope_artifacts`、`system_metadata`、
  `engine_resource_snapshots`。
- 对话：`sessions`、`messages`、`chat_search_documents`、`chat_search_fts`。
- 上传与资源：`upload_batches`、`upload_files`、`upload_candidates`、`data_resources` 及资源替换/删除预览。
- 模型：`workspaces`、`workspace_drafts`、`draft_dataframes`、`model_versions`、`model_dataframes`、
  `publish_receipts`。
- 研究配置与工作流：`study_configurations`、三类研究输入子表、`managed_workflows`、
  `workflow_input_snapshots`、`workflow_attempts`、`retry_previews`。
- 脚本与运行：`script_resources`、`simulation_runs`、`result_datasets`、`run_deletion_previews`。
- 派生：`result_analysis_runs`、`result_analysis_inputs`、`dataset_lineage_snapshots`、`dataset_views`、
  `run_comparisons`。
- 删除：`version_deletion_previews`、`session_deletion_previews`、`run_deletion_previews` 和资源、运行、结果的
  tombstone 字段。

## Invariants

每个 session 只有一个 workspace，每个 workspace 最多一个 draft；草稿和版本内的 `table_name` 唯一。
发布版本的内容与 DataFrame 行由触发器禁止修改，同一 workspace 的存活 `content_hash` 唯一。active version
必须属于当前 workspace。

`model_versions.description` 是最多 200 个 Unicode 字符的冻结展示信息，不参与 `content_hash`。相同内容再次发布时
复用已有版本及其原描述，不能借重复发布改写描述；空描述由服务端根据规范 diff 生成确定性摘要。

`messages` 的普通对话记录保持追加写入；可更新操作卡以非空 `operation_id` 在同一 `session_id + kind` 下唯一，内容变化时在
原行递增 `revision`，相同终态重放不创建新行也不推进 revision。`upload_batches.revision` 由数据库在每次事实更新后单调递增；
写入根据 upload/config revision、workflow 执行/修正序号和状态顺序
拒绝延迟旧卡覆盖新卡；已经落库的终态不能被不同终态改写。消息搜索摘要由触发器随卡片更新。会话只有 `live` 时才允许
写入消息、工作区、上传、资源、研究配置、脚本、运行、分析和工作流；进入 `deleting` 后数据库触发器阻止绕过 application 层的
新领域写入。

运行必须绑定同一 session 的脚本，模型版本/内容 hash 只在该门面实际需要模型时冻结，
`(session_id, client_run_id)` 唯一；运行保存冻结输入、脚本 artifact/hash、engine contract、Agent bundle/skills。
脚本消息锚点只能由服务写入同一 session 的 script 消息且设置后不可更换。
当前 `result_datasets` 必须在 `run_id`、`analysis_run_id`、`cosim_run_id` 中恰好选择一个生产者；
`result_dataset_sources` 视图统一提供会话及模型来源，不能把联仿结果归入普通 `simulation_runs`。

删除结果时 `artifact_id` 置空且同时写 `deleted_at_ms/tombstone_json`；存活结果则反之。派生结果的
`dataset_lineage_snapshots` 保存来源 ID、名称、schema/hash 和生产者摘要。

`dataset_views` 是用户保存的不可变图表，而不是另一条 `result_datasets`。每行绑定同 session 的
`source_dataset_id`，并冻结受控配置及 hash、`chart-model-v1` 合同版本、诊断、Plot Data schema/hash/行数/点数/字节数
以及来源名称/schema/content 快照。`artifact_id` 指向独立物化的 Snappy Parquet Plot Data；来源结果 tombstone 后该引用与
快照仍可读取。`(source_dataset_id, client_operation_id)` 保证保存幂等，同一存活来源内 `name` 唯一。存活图表必须有
artifact 且没有 tombstone；删除时原子清空 artifact、写 `deleted_at_ms/tombstone_json` 并释放自己的引用，不改写来源和
其他图表。图表没有可变 update 路径，复制通过新的预览与保存操作创建新行。

## Ownership and queries

所有 repository 查询显式接收 `UserId`，通过 session 连接验证所有权。错误 ID 与跨用户 ID 都返回
`RepoError::NotFound`。storage scope ID 只来自认证 principal，不接收客户端值。

模型表只读查询从 `model_dataframes -> model_versions -> workspaces -> sessions` 或
`draft_dataframes -> workspace_drafts -> workspaces -> sessions` 验证所有权。草稿查询还比较调用方提交的
draft ID 和 revision：只有已确认属于当前用户的资源才可返回 revision 冲突，外部 ID 仍为 404。读取仅解析
现有 artifact，不更新 active 指针、draft revision、artifact 引用或任何业务表；所有权校验与打开文件在
ArtifactService 的 read gate 内完成，release/GC 使用 write gate，避免已校验读取与并发回收竞争。本功能不增加 migration。

研究/workflow/run 仓储继续以 `ManagedWorkflowRepo`、`WorkflowInputRepo` 和 `RunRepo` 作为稳定 facade，但事务实现按所有权拆分。
`workflow_input.rs` 唯一解析冻结 Struct snapshot、replacement successor 和 legacy overrides；managed workflow 的确认、retry、
attempt/终态及恢复分别在 `managed_workflow_confirmation.rs`、`managed_workflow_retry.rs`、
`managed_workflow_attempt.rs`、`managed_workflow_recovery.rs` 中实现，共用同一用户作用域 aggregate loader。
`run_deletion.rs` 独占 run 删除 preview/token/impact/tombstone 事务。子模块只接收稳定 ID、hash、冻结 JSON 和显式 command，
不会接收 application service DTO，也不会拆开原 immediate transaction。

## Artifact references

`artifact.rs` 的 `commit_draft_in_transaction` 是唯一 CAS commit 算法：在一个 immediate
transaction 中检查 scope 与配额、按 hash 去重、发布 blob、创建新 artifact/link 并结算
`used_artifacts/used_bytes`。blob 发布使用原子 rename。普通提交、批量结果和上传原文件共用该内核；
上传外层只校验用户/批次状态和已有指针。首次提交与 `upload_files.source_artifact_id`
写入保持同一事务；指针已存在的同 hash/size 重放不再 retain。

`artifact_refs.rs` 是已有 scope link 计数的唯一写入边界。`retain_refs` 先按 artifact ID
聚合重复逻辑引用，`retain_ref_count` 使用 checked arithmetic 写回精确计数，`release_refs` 按同样的
逻辑次数对称释放。缺失 link、非正 retain、溢出或释放下溢都失败关闭，由调用方的 immediate
transaction 回滚先前更新。retain 不改变唯一 artifact usage；只有首次创建 scope link 或最后一个引用
删除 link 时才增减 `used_artifacts/used_bytes`。用户 scope 只由仓储内的 `UserId` 解析，不接受
客户端 scope ID。

版本、资源、运行和工作流 repository 仍拥有引用集合、事务时机、领域 stale/404 映射和
tombstone；它们不直接编写已有 link 的计数 SQL。领域删除可在同一事务释放，或在元数据事务成功后由
service 幂等 release；原有删除/tombstone 边界不改变。零引用 blob 由 GC 清理，历史冻结输入通过
artifact 引用或墓碑继续可审计。上传确认、失败、放弃或过期则按仍待处理的子事务单独结算
staging reservation，reservation 不并入已提交 usage。

所有 artifact 发布持有共享发布锁，结果批量发布和 GC 持有独占锁。受管运行把全部结果 artifact 引用、
`result_datasets`、run 与 workflow 终态放进同一个 immediate transaction；事务回滚会在独占区段删除本轮新写入对象。
启动和运行期 GC 同时扫描 `objects/`，回收进程崩溃留下且数据库中不存在的 CAS 对象。

`upload_batches` 以 `(session_id, client_batch_id)` 幂等，保存总状态、model/resource 两个子发布状态以及重新上传时
受同会话所有权约束的 `replacement_resource_id`；确认时保存可选 `confirm_operation_id` 和规范请求 payload hash，操作 ID
相同但请求不同会被拒绝。确认正在执行或批次已经全部确认时不能更换操作；一次确认收敛为非终态的
`ready_to_confirm|partially_confirmed` 后，可由新操作重试失败侧，已发布侧的决定和 receipt 保持冻结。候选决定写入、`confirmation_started` 和
`confirmation_in_progress` 在同一事务提交，确保确认输入与执行锁原子冻结；后者只在子事务执行期间作为互斥锁，汇总
成功或失败以及异常返回时释放，启动恢复会清除遗留锁。候选替换和用途更新也检查该锁。活动确认期间 DELETE 放弃返回冲突，到期清理延后，均不会
被持久幂等键永久阻塞；启动恢复只对 `confirmation_started` 的批次在判断过期前按已持久化的两个子事务状态执行一次 `finish_batch`，确保仅认领但尚未冻结输入的请求不会被误判，子事务已全部
提交的批次收敛为 `confirmed` 并结算 reservation；
`upload_files` 保存服务端私有暂存位置和来源 hash，公共 DTO 不返回路径；`upload_candidates` 保存 sheet、规范
Parquet artifact、实际 schema/hash/行数、目录推断证据和用户用途决定；`alias_explicit` 直接冻结 alias 是否由用户显式指定，重放不得根据已经更新的建议值重新推断。接收前在 immediate transaction 中增加
`storage_scopes.reserved_bytes`，并发批次不能超卖。`ready_to_confirm` 不包含已发布业务资源；确认后 model/resource
两个子事务独立原子提交，成功侧 receipt 不会在部分重试中重写。部分成功后只保留失败侧候选引用的暂存文件、来源
artifact 和规范 artifact；Skip 候选立即回收，成功侧立即结算 reservation，且候选不能从 Skip 或另一用途迁入已发布侧。
确认响应分别返回两个
可空 receipt，幂等重放复用已持久化内容。

上传确认事务由 `UploadConfirmationRepo` 单一拥有：claim/begin/end 锁、普通模型候选应用、普通资源发布、案例整体切换、子事务失败
记录和 `finish_batch` 都从该 repository 进入。普通上传仍以两个 immediate transaction 独立提交，案例切换仍由一个事务完成模型
草稿应用、版本发布/激活和配套资源替换；二者复用同一组上传确认事务 helper，但不与 `VersionRepo` 的一般版本发布 receipt 合并。
`DataResourceRepo` 只保留资源查询、promotion、structured replacement 和 deletion；后两类事务只是物理拆到同一 repository 类型的
子模块。`VersionRepo` 的删除 impact/preview/delete 同样拆为子模块，workspace、草稿发布、内容 hash、激活和发布幂等语义仍在主体。
这些边界调整不新增 migration，也不改变表、约束、token hash 或 artifact 引用时机。

迁移 `00000000000005_aoe_strategy_bundle` 为 `data_resources` 增加 `resource_kind`
（`dataframe|aoe_strategy_bundle`，默认 `dataframe`）与 kind 索引，并重建不可变 payload 触发器；AOE 策略包仍是会话级不可变
资源，复用 alias、artifact、quota、lineage、replacement 和 deletion 合同，但 `schema_json` 保存 manifest/policy/文件摘要，
`row_count=0`，普通 Parquet reader、图表和分析输入必须按 kind 拒绝。当前 schema 摘要保存统一 `manifestSchema`、
`schemaVersion=1`、policy、manifest hash、有序模型和 points、可空 case；更新包只能发布新资源，不能改写旧 artifact。
迁移 `00000000000006_source_kind_check` 重建
`result_analysis_inputs` 与 `dataset_lineage_snapshots`，使 `active_model` 来源通过既有 CHECK；迁移
`00000000000007_result_datasets_cosim` 用 SQLite rebuild 为 `result_datasets` 增加可空 `cosim_run_id`，保持 run/analysis
行、索引、外键与 `tombstone_run_results` 触发器，并新增 `(cosim_run_id,result_name)` 唯一约束和
`result_dataset_sources` 视图。0007 在 migration 目录使用 `run_in_transaction=false` 切换 `foreign_keys`。
迁移 `00000000000008_comparison_dataset_pair` 同样以 rebuild 扩展 `run_comparisons`：run ID 与 dataset ID 均可空，
CHECK 要求二者恰好成对出现一组，数据集外键引用 `result_datasets`，既有 run-based 行原样保留；down 删除 dataset-pair
记录后恢复旧 CHECK，不能把数据集比较降级成伪造的运行比较。迁移 `00000000000009_cosim_run_deletion` 为
`cosim_runs` 增加可空 `deleted_at_ms`/`tombstone_json`，为 `cosim_result_datasets` 增加 `deleted_at_ms`，并建立
`cosim_run_deletion_previews`（token hash、用户、run、影响 hash/json、过期时间）；删除保持行用于血缘，读取统一
过滤已删除 run 和审计结果，预览 token 只能使用一次影响快照。

`data_resources` 保存 opaque ID、会话唯一 normalized alias、可选 schemaRef、来源、schema/hash/行数、不可变
normalized/source artifact 和 replacement/lineage。`live|needs_rename` 参与当前 alias 唯一索引；`replaced` 只供
历史血缘按 ID 读取；`deleted` tombstone 的两个 artifact 外键必须为空。删除事务先使未确认研究配置失效，再清空
直接 artifact 外键；冻结工作流、分析输入和已物化输出各自保存 artifact 引用或完整 schema/content hash 快照。
同一上传文件产生的多个资源共享 source artifact，并按资源引用数计数；发布事务把 `upload_files` 持有的原文件引用
转移给首个资源，额外资源增加引用，随后清空文件指针。这样会话删除只按实际持有者释放一次；同一 storage scope 的
其他会话即使复用相同 hash 也仍可读取。原文件 CAS commit 与 `upload_files` 指针写入在同一 immediate transaction
中完成，并发 confirm 重放只获得同一引用。候选/文件/preview 所有权指针的清理与逻辑 refcount 递减也在同一事务中
逐引用结算，不按 artifact ID 去重；进程退出或 repository 失败会整体回滚。只有最后一个引用删除后才允许 GC。

`data_resource_replacement_previews` 保存尚未发布的规范 artifact、待用资源 ID、Struct schema/values、expected hash、
影响摘要和过期 token；preview 本身不写 `data_resources`。确认才建立新资源并执行 Replace/SaveAsNew，Cancel 释放
待用 artifact；同一用户、同一资源的新 preview 会删除并释放被取代 preview 的 artifact；服务启动及每分钟后台任务
批量删除过期 preview 并按用户 storage scope 释放 artifact，过期确认也会同步回收。重新上传和独立 Struct 资源工作台的 Replace
都会使引用旧资源的未确认研究配置失效，并在新资源 lineage 中记录 action、源资源 ID、被替换资源 ID
及原 schema/content hash。`result_analysis_inputs` 和 `dataset_lineage_snapshots` 使用
`active_model`/`dataset`/`data_resource` 三选一来源：对应稳定 ID 字段互斥，active 模型额外冻结
`model_version_id + model_dataframe_id`。所有来源始终保存 alias/ordinal、名称、完整 schema、schema hash、content hash
和 producer；源版本、结果或资源后续删除不会改写既有分析输入和派生血缘。分析 run 同时冻结不可变 RSS artifact、bundle/skill
refs、engine contract 与 resource snapshot；详情只读取这些冻结记录，不回查 live 来源。

`study_configurations` 保存门面 ID/hash、engine snapshot、状态、单调 revision、原始意图和可选来源 workflow；
`study_input_bindings` 只保存门面声明的 model table 或可空普通资源 ID，Struct 草稿的 `baselineValues` 和 Data mapping 摘要放在
受控 `mapping_json`；研究配置不保存 replacement action。`study_struct_values` 保存按规范 schema 校验后的字段；
`study_result_selections` 以 ordinal 保存有序唯一结果。仓储每次查询都通过 session 校验用户，编辑使用 immediate
transaction 比较 revision 并整体替换三个子表。资源替换/删除会把引用它的非终态配置置为 `invalidated`；已确认
工作流只读自己的冻结 input snapshot。Struct 用户参数与门面结果 selector 都不写成新的长期资源；冻结 snapshot 的可空
`resource_id` 与可空 `source` 对象标识长期模板，顶层 `artifact_id/content_hash` 与 `effective` 对象标识实际执行的不可变
Snappy Parquet。`effective` 同时记录完整 `values`、`userOverrides`、`selectorOverrides` 和合并 `overrides`；无模板输入的
`resource_id/source` 为 `NULL/null`。私有 artifact 由 workflow/run 引用计数持有，不进入资源 alias 或候选查询。

列映射先按目标 schema 在应用层生成 Snappy Parquet，再通过统一上传候选事务发布新 `data_resources` 行；发布时即
写入 `source_kind=mapping` 和源资源/目标 schema/列映射血缘，避免发布后修改不可变 payload。配置确认事务重新校验
revision/snapshot/hash，在同一事务内确认配置、新增 workflow/provisional run、逐项冻结私有 Struct 输入
artifact 并建立持久进度消息。需要新物化的 Struct overlay 先由 application 只写 staging；仓储通过统一 artifact batch
在上述同一事务中创建 CAS/link、解析 batch index 并写入 frozen input。重放、竞争或任一校验失败都不会提交未消费 staging、
artifact link、配额、workflow/run 或 input snapshot。`client_operation_id` 在会话内唯一，确保重复确认不重复工作；partial unique index 保证
每会话只有一个非终态 workflow。

首次受管 run 在脚本尚未产生时允许脚本资源/artifact/hash 三列同时为空；该例外只适用于 `run_kind=managed`。一旦候选
脚本成为用户可见终态，三列、同会话 script 消息锚点和 workflow 最终引用原子写入，数据库触发器禁止清空或改换锚点。
`workflow_attempts` 保存不可变候选 artifact、父 attempt 和脱敏诊断。公开引擎 stdout/stderr 元数据和受控大模型分析作为
`result_diagnostics_json` 的可选字段随 attempt 持久化；相邻脚本是否实质变化由父子 attempt 的不可变内容 hash 派生，不新增可变列。
workflow 输入、candidate、最终 script 与 run 分别
持有 artifact 引用；会话删除逐引用释放。正常完成、用户取消和启动恢复共用终态事务：存在候选时均发布最后一个候选为
不可变 script/message/run 锚点，确实尚无候选时才允许终态 managed run 保持空脚本三元组。启动恢复把非终态 workflow、candidate/executing attempt 和 provisional run
收敛到明确失败态。

Task 10 执行时，generation candidate 不占修正预算，每个 repair candidate 在持久化时递增
`managed_workflows.corrections_used`。attempt 依次记录 `candidate/contract_rejected/executing/engine_failed/result_rejected/succeeded`
状态、实际退出码、脱敏 stderr、完整/保留/发送 hash 与字节数；分析失败不清除先落库的公开诊断。原始有界 stderr 只由
`stderr_audit_artifact_id` 引用，不进入公共 payload。成功终态事务同时插入全部 `result_datasets` 并绑定最终 script/message/run；
失败、取消或事务回滚不插入部分结果，私有 result-dir 被清理。

普通运行的 `input_snapshot_json` 保存实际使用的可空 active 模型版本/hash/表 artifact 以及 Data resource
ID/alias/schema/hash；创建事务为脚本和全部输入 artifact 增加独立引用，因此资源覆盖或删除不会改写既有 run。普通运行
结果也使用 publication 独占锁，在一个事务内提交全部 artifact 引用、`result_datasets` 和 run 成功终态；失败时在锁内
回滚本次新增 CAS 文件。adapter 失败先在 `simulation_runs.error_json` 中不可变保存失败码/阶段、脱敏日志和
`analysisStatus=pending`，再发布终态进度。后台 enrichment 只能对当前用户、未删除、已失败且仍为 pending 的 run
单向写入 `complete|unavailable`，不能改写日志或终态；启动恢复把遗留 pending 收敛为 unavailable。`run_deletion_previews` 保存短期 token hash 和完整影响 hash；确认删除复核终态、直接结果集合与
busy consumer，释放脚本、输入和直接结果引用后写 run/result 墓碑，派生和提升资源保留冻结生产者/schema/hash 血缘。

`retry_previews` 以来源 workflow 保存当前 active/资源差异和待重建 Struct overlay 的影响 hash；资源比较使用
snapshot `source.contentHash`，不能把 `effective.contentHash` 误判成长期模板变化。输入未变化时直接复用有效 artifact 并创建
`source_workflow_id` 指向来源的派生 workflow；模板变化时只接受原资源或 `lineage.replacesResourceId` 显式 replacement 后代，
拒绝仅同 alias 的资源、循环和超过 64 层的血缘，再按 user/selector 分类覆盖重建；历史记录缺少分类字段时回退到合并
`effective.overrides`。无来源 Struct 不查询 alias，直接复用冻结有效 artifact。确认事务复核
来源 ID/artifact/schema/content hash 后冻结新的私有 artifact。成功 Agent 脚本重新运行使用同一重建规则；run 创建事务
复核来源并持有有效 artifact。应用层在读取可变输入前先按 session/用户和 `clientRetryId`/`clientRunId` 查询既有不可变
workflow/run，仓储事务仍保留同一幂等检查以关闭竞争窗口；失败会释放未消费的暂存引用。派生脚本通过
`source_script_resource_id` 指向原失败脚本，两个脚本及各自 run/message anchor 都保持不可变。

## Search and recovery

会话标题、消息中的可读摘要、上传摘要、脚本和运行摘要写入 FTS5 trigram 外部内容表；脚本全文、原始 stderr 和私有路径不进入
搜索正文。消息命中保留稳定 message ID，以便 API 在同一存活会话中验证目标后读取精确的连续 around window。索引损坏只让
搜索返回 503，不影响会话和消息读取。

`session_deletion_previews` 保存短期 token hash、影响摘要/hash 和过期时间；确认删除必须在 immediate transaction 中重新计算
当前影响；hash 同时计入可变草稿及其 DataFrame revision/artifact、未发布 upload batch、source/candidate artifact 和资源 replacement preview，不能以旧 token 绕过内容变化或新增占用。
会话先转为 `deleting` 并立即从普通查询隐藏，再由统一 cancellation token 停止 Agent/engine 工作并清理其 artifact
引用。清理中断时，同一预览 token 可恢复幂等清理，其他 token 仍被拒绝；nullable artifact 外键按实际非空引用释放，
不会因已 tombstone 资源而卡住删除状态。清理完成后删除业务记录，最终保留标题为“已删除会话”的最小 `deleted`
tombstone。重复删除不重复释放引用。启动恢复将未完成上传、
工作流及 queued/running 运行收敛到各自明确状态，不重写已提交资源。

## HELICS 联合仿真研究

`cosim_studies` 保存多网络研究配置：会话、模板案例、HELICS snapshot、状态
（`draft|ready_to_confirm|confirmed|invalidated|cancelled`）、单调 revision、
原始意图和受控 JSON 配置。配置只保存稳定 ID（模板、每网络 model version、Data
资源、PCC、结果选择），不保存路径或命令。`cosim_study_revisions` 以
`(study_id,revision)` 保存每个 revision 的不可变配置副本和 SHA-256；确认冻结当前
revision，不覆盖历史。所有查询显式接收 `UserId`；跨用户/不存在统一 NotFound。
资源或模型版本失效时，未确认配置在下一次读取时收敛为 `invalidated`；已确认配置
保留冻结 revision 供历史血缘使用。

最近配置查询先验证 `UserId` 对会话的所有权，再按 `updated_at_ms DESC,id DESC`
读取最近的非 cancelled 配置，包含 confirmed/invalidated 供重开与刷新恢复。
取消与更新、确认使用同一 SQLite 即时事务边界，revision 和可编辑状态必须在取得
写锁后检查。数据内容身份来自 `normalized_artifact_id` 对应 artifact 的 SHA-256，
不能拿 `schema_hash` 代替内容 hash；模型母线成员与 Data 约束以拥有权限的物理
Parquet 为准，不信任仅有非空 ID 或自述 schema 的配置。

## HELICS 运行与结果

`cosim_runs` 以 `(session_id, client_run_id)` 幂等保存研究 revision、HELICS snapshot、配置 hash、
内部私有工作目录、状态与脱敏错误。接受事务先核对 confirmed 配置、revision 和仍存活的模型/Data 内容，
再保存 `input_snapshot_json`（完整确认配置、每个相对输入路径和 artifact ID），并为每个实际输入增加独立引用；
相同 artifact 出现多次时逐引用计数。排队后不再查可变研究、模型版本或 Data 资源，删除来源不会改变执行输入。
同一请求重放先返回已有运行，不占队列，也不依赖来源是否仍存活。新运行的确认 snapshot 必须等于实际执行快照。

执行与普通运行共用 `RunScheduler` 的全局、用户、会话和排队容量，以及 `SessionCancellationRegistry`；
每次接受使用独占创建的随机 `cosim-runs/run-<48位hex>` 目录。只有取得执行许可且 queued→running
事务成功后才导出冻结输入，同时写入真实 `started_at_ms`。PCC 使用确认配置；结果选择写成真实 Snappy Parquet
（`dataset: String`、`selected: Boolean`），通过 `study.result_selection` 命名输入传给引擎。

`cosim_result_datasets` 保存 dataset 名称、下载文件名、schema/hash、行数、字节、SHA-256、CAS `artifact_id` 和可空
`result_dataset_id` 审计指针。成功运行的每个实际结果名同时写入普通 `result_datasets`（`cosim_run_id` producer），
与 run 终态同一事务提交；旧表只作为审计索引，普通分页/下载/分析/图表/比较/删除统一读取
`result_datasets`/`result_dataset_sources`。0004 之后已有 artifact 的历史联仿结果在 0007 迁移时回填并链接；缺少 artifact
的旧成功结果仅能按下述受控迁入流程读取，迁入后补齐普通数据集索引。
新结果只有全部通过检查并满足确认选择后才允许发布；CAS blobs、用户配额、全部 artifact 引用、dataset 行和
running→succeeded 在独占发布锁下通过同一个 immediate transaction 提交。取消、失败和成功仅允许从非终态迁移，
因此先提交的终态不可被覆盖。配额不足或终态变化会整体回滚引用/数据集并删除本轮新 blob，不发布部分结果。
成功结果通过所属用户的 CAS 引用读取，公开 DTO 不包含 DATA_DIR 路径。终态后回收本次私有输入、结果和报告目录。

单结果删除和联仿运行删除在各自 immediate transaction 内同步清空关联审计行的 `artifact_id` 并写入
`deleted_at_ms`；保留 `sha256` 与 `result_dataset_id`，审计行不持有额外 CAS 引用。引用释放后不遗留阻塞
artifact GC 的外键。迁移 `00000000000010_cosim_audit_cleanup` 修复已删除审计结果、已删除运行及已删除普通
结果对应的历史审计引用，不重复释放引用、不改变存活结果；down 不恢复已经释放的引用。

迁移 `00000000000004_cosim_artifacts` 只增加冻结 JSON 与可空结果 artifact 外键，不静默删除旧行或旧成功结果。
升级前成功结果首次读取时，校验其私有目录边界、普通文件、Parquet schema/行数/字节和记录 SHA-256，
然后在同一配额事务中迁入 CAS、创建普通 `result_datasets` 并回填审计指针；两张表共享一份逻辑引用。
迁移 `00000000000011_cosim_legacy_datasets` 为已经由旧代码迁入 CAS、但缺少普通数据集的存活成功结果补齐索引，
不重复 retain；down 不拆除已发布的数据集血缘。并发读取只增加一次引用；HTTP 断连不丢弃发布/回滚任务。
配额不足返回 `storage_quota_exceeded`，提高配额后可继续读取迁入。原成功目录保留到明确删除所属会话，
启动恢复全局检查同目录的其他存活成功运行；删除单次运行或会话也全局检查其他存活目录持有者，
只有最后一个持有者明确删除时才回收共享的历史目录。

会话删除影响包含联仿研究 revision、运行、结果和冻结输入引用；关闭会话的事务同时取消非终态联仿，
再通知并等待内存中的执行任务退出。清理事务逐引用释放冻结输入与结果 artifact，并级联删除联仿研究/运行/结果；
只回收数据库明确属于该会话、名称符合内部约定的工作目录。启动恢复将 queued/running 联仿收敛为
`failed/recovery`，错误码为 `service_restarted`，并仅清理这些记录中没有已发布 dataset 的已知私有工作目录。
已有成功、失败和取消终态不会被恢复操作改写；冻结输入引用仍保留用于历史审计，直到运行或会话删除时释放。
Data 资源删除影响中的冻结引用计数只统计未删除联仿运行，运行 tombstone 中的历史 JSON 不再计入持有数量。
