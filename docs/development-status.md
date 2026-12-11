# V4 开发状态

> 当前实现：负荷预测等辅助 DataFrame 使用独立数据资源库，不进入模型版本；V4 基线从空数据库建立，
> 不迁移或兼容 V3 持久化数据。已确认需求见
> [`2026-10-26-independent-data-resources-design.md`](superpowers/specs/2026-10-26-independent-data-resources-design.md)。
> 详细实施步骤见
> [`2026-10-27-v4-independent-data-resources-managed-studies.md`](superpowers/plans/2026-10-27-v4-independent-data-resources-managed-studies.md)。
> 当前 eig-rs 已提供全部门面的完整传递输入、Struct 参数卡和结果 schema，外部机器合同门禁已经满足。V4 Task 1
> 的空库持久化合同、Task 2 的动态研究门面目录、Task 3 的有界进程执行边界、Task 4 的可恢复统一上传批次和
> Task 5 的独立数据资源发布/管理、Task 6 的目录驱动研究配置、Task 7 的 durable 工作流消息、历史锚定与会话删除合同、Task 8 的 V4 对话 Agent bundle、Task 9 的受管工作流持久状态机、Task 10 的生成/执行/自动修正、Task 11 的脚本重跑、失败重试和运行删除、Task 12 的统一上传与数据文件工作台、Task 13 的研究确认与受管执行前端、Task 14 的确定性全链路验收，以及 Task 15 的真实依赖发布门禁已经实现。
> 当前运行合同为V4，Agent bundle为V5 `v5.2.1`，两者版本含义不同。下方带日期记录保留当时的验收口径；
> 当前能力以源码、manifest和当前设计文档为准，历史plans/spec仅保留实施记录。

## V4 implementation progress

| Task | Status | Evidence |
|---|---|---|
| Task 1：空库 schema、配置与合同基线 | complete | `6607387`，V4 schema/config/manifest 聚焦测试 |
| Task 2：动态 DataFrame 研究门面 | complete | 独立 catalog 版本、动态门面真实目录门禁、隔离诊断、传递 schema/hash、current snapshot 事务 |
| Task 3：统一 tensoreval 进程边界 | complete | 双流有界捕获/完整 hash、运行中结果监控、无固定执行超时、future drop 时终止进程组、最终严格扫描、无部分结果 |
| Task 4：统一上传、解析设置与用途确认 | complete | upload batch API、24h 可配置 TTL、并发 reservation、CSV/Excel/Parquet/DSS/案例候选、20+para 拆分、动态 catalog 表头推断 |
| Task 5：独立数据资源发布与管理 | complete | model/resource 双子事务、普通 Data/Struct 资源、替换/删除/提升、资源分析、4 个 Agent 工具 |
| Task 6：目录驱动研究配置 | complete | revision 状态机、动态 model/Data/Struct/结果卡、唯一资源自动绑定与真实多资源消歧、server-owned 结果 selector、受控列映射、待确认结果可继续编辑、最终确认准备合同、3 个 Agent 工具 |
| Task 9：受管工作流状态机 | complete | 原子确认、用户参数与结果 selector 私有 overlay、可空 source/effective 冻结输入且不发布 Struct 资源、provisional run、专用 ScriptAuthor、candidate/父 attempt、查询/取消 API、启动恢复 |
| Task 10：脚本生成、执行与自动修正 | complete | RSS 必需语法章节优先注入 generation/repair、结构合同强制多结果方括号解构、冻结输入树、共享调度与会话取消、tensoreval 立即执行、3 次修正/4 次执行上限、原样修复只审计不重跑、64 KiB 脱敏 stdout/stderr、带日志引用的结构化失败分析、精确结果合同、独占原子结果发布与崩溃孤儿回收 |
| Task 11：脚本重跑、失败重试与运行删除 | complete | 最新所需输入冻结、用户/selector overlay 按显式 replacement 血缘跨 retry/rerun 重建、source-less 与旧 snapshot 兼容、开放/精确结果合同、派生 retry workflow、输入差异确认、普通 run 持久失败日志/智能分析、run/result 原子 tombstone、artifact 引用释放 |
| Task 7：durable 消息、历史锚定与会话删除 | complete | 3 种 revisioned 操作卡、`messageId:revision` SSE、连续 around window、影响 token 删除与统一取消 |
| Task 8：V4 Agent bundle 与受控工具 | complete | `v5.2.1`、6 个按需 skills（含 `study-planning@1.7.0`、`aoe-strategy@1.2.1`）、36 个对话工具；对话 Agent 可按需读取 active 模型、当前结果和本地 DataFrame 后直接生成受控 RSS，最多四次分析调用、12 轮对话；无聊天普通脚本创建、图表创建、自动确认或旧规划权限 |
| Task 12：统一上传与数据文件工作台 | complete | 旧模型导入前端已移除、durable batch 摘要恢复、用途/隐藏 sheet/双子事务确认；案例完整卡归入模型工作区，普通上传完整卡归入数据文件页；资源分页预览/下载/删除/replacement、模型版本描述 |
| Task 13：研究确认与受管执行前端 | complete | 对话内上传摘要与可按配置记忆收起状态的研究配置卡、只呈现待处理输入、参数模板只读与运行覆盖提示、server-owned selector 隐藏、错误自动展开、目录类型参数、revision stale 刷新、attempt/取消/失败重试、精确脚本定位、run 删除影响确认 |
| Task 14：确定性全链路测试与功能追溯 | complete | 34 条 Playwright 旅程；当前门禁数量以 `check-functional-coverage` 本次输出为准 |
| Task 15：文档、真实依赖门禁与发布切换 | implemented / gate blocked | 214案例真实投影与8类profile运行通过；AOE格式修复后完整真实引擎43项通过；12月3日HELICS大小写compose失败尚未关闭；真实LLM、正式包及部署独立验收 |
| 用户配置图表工作台 | complete | 六类受控配置、capability/预览/保存/会话发现/删除七条 API、不可变 Snappy Parquet Plot Data、来源删除后恢复、390px 与跨用户浏览器旅程；不授予 LLM 图表权限 |
| HELICS 联合仿真 | implemented / compose identity blocked | `PSA_HELICS_BIN` 可选；独立 `CosimEngine` 完成 project/validate/compose/run、Parquet 清单/哈希与进程组取消；多网络配置、运行/结果 API、前端工作台与 8 个 Agent 工具已接入。V5 起成功结果同时发布为普通 `result_datasets`（带 `datasetId` 与 `result_dataset_sources`），可进入统一结果工作台；比较支持运行对与显式 dataset-pair（含 cosim 同名结果）。真实 one-MG 配置→组合→运行→结果回归通过；Agent 可发现最新研究与运行；终态运行删除支持影响预览、token 校验、artifact/工作目录清理和会话删除统计 |

旧模型导入前端协议和旧确认界面已经移除，不提供兼容层。Playwright 已统一使用 V4 upload batch、
数据资源和受管研究全链路旅程。

## 2026-12-01 联合仿真配置审查修复

Z5 仍是配置层：保存和确认验证必需时间卡、实际 Data Parquet 内容身份与输入约束，
以及所选模型的真实 PCC 母线成员；取消以即时事务保护 revision 和状态。工作台通过
按用户和会话的最近配置 API 恢复保存后的配置及已冻结只读状态。结果选择只接受
已有物理输出能力的五项。确认只表示配置冻结；私有案例编译、workflow/run、结果发布
与 HELICS Agent 工具闭环仍未交付，不能据此标记 Z6 完成。

本轮 HELICS 配置 9 项、快照 16 项、adapter 22 项及共享进程集成 30 项通过；
前端 308 项与生产构建通过。夹具并发 20 轮压力验证通过，全目标全功能 Clippy 通过。
引擎完整原生回归 257 项通过；core 隔离最终命名版本另复验 EV/迭代 19 项，
真实发行入口使用最终二进制副本跑过两轮联邦（单项旅程 100.34 秒），并核对五类结果。
完整后端回归仍有 13 个非 HELICS 测试目标失败（普通分析、上传、旧资源及受管工作流等）；
脚本修复取消测试存在未到达屏障后的无界等待，已记录并终止该测试进程。不能据此宣布全仓门禁通过。
功能目录 319/319 公共合同已登记且无未知合同，PR 追溯仍缺 57 条浏览器成功路由证据，
为 361/373（96.7828%），未把 Rust HTTP 单测当作浏览器证据。

## 2026-12-01 V5：AOE 策略包与 HELICS 结果数据集

- Agent bundle 升为 `v5.0.0`，目录 `backend/resources/agent/v5/`；6 个按需 skill（新增
  `aoe-strategy@1.0.0`）和 36 个工具。V5 新增 `list_strategy_bundles`、`read_strategy_bundle`、
  `create_strategy_bundle`、`bind_study_strategy` 以及 HELICS 发现工具 `list_cosim_studies`、
  `list_cosim_runs`；`compare_simulations` 扩展为运行对/数据集对双目标。旧 `v4` bundle 保留为历史。
- 已对齐 2026-12-01 eig-rs 的 AOE 文档更新：points 仅 `kind`/`element` 必需，alias/phase/terminal/
  winding/command/delay 按名可选，command 接受 true/false、1/0、yes/no；24 种 kind 中仅 7 种可写；
  Simple_Repeat 周期必须为正，事件 `Timeout(ms)=0`；校验器、`aoe-strategy` skill 与测试已同步，
  并区分 PSA `SyncAoe` 与 PLCC 异步 `Dispatcher` 的运行时差异。
- AOE 策略闭环：上传根含 `manifest.json`/`points.csv`/`case.json`/`models/*.csv` 的 ZIP，经 manifest v1/v2、
  policy、路径、文件集合、哈希、points（`kind`/`element` 必需、alias 可选、command 编码与 delay 规则）和模型
  七列（事件 `Timeout(ms)=0`）校验后生成确定性 canonical ZIP，并发布为不可变
  `data_resources.resource_kind=aoe_strategy_bundle`；Agent 可用受控 CSV 文本生成同一资源。策略包不进入
  Parquet/图表/分析读取，下载返回 canonical ZIP。
- QSTS 绑定：`strategy` 是可选第 34 个输入。未绑定时确认快照省略该 alias 并生成原生调用；绑定时冻结资源
  ID/schema hash/artifact hash，执行输入树解包到 `strategies/<alias>/` 并写入单行
  `strategy_dir`/`enabled=true` Parquet。启用策略要求 `solution.control_mode=TIME`、空 fault、无
  `execution_trace`；`strategy_summary`/`strategy_step` 仅在绑定后可选择。引擎 `aoe_strategy_*` 错误会映射为
  稳定错误族、标记为不可修复并直接终态化，不进入 ScriptAuthor 修正循环。单简单结果名裸绑定，多结果/复杂名
  使用方括号；脚本目标顺序由合同校验，执行结果按冻结名称匹配，不依赖结果目录枚举顺序；每个实际结果名发布独立
  `result_datasets` 行。
- 已对齐 sparrowzz 的 HELICS 文档迁移：案例与 `catalog.json` 留在 `dss/helics`，HELICS 文档移到
  `dss/docs/helics-*.md`，机器 catalog 移到 `dss/docs/catalog/helics-*.json`。加载器按双根校验文档 manifest、
  document index、engine 合同和能力子集；发布器冻结到 `source/dss/{helics,docs}`，共享 docs 根只复制 manifest
  声明的 HELICS 文件。已用真实 sparrowzz 树和本地 `psa-helics-federate` 验证 load + publish。
- HELICS 结果：迁移 `00000000000007_result_datasets_cosim` 为 `result_datasets` 增加 cosim producer、
  `result_dataset_sources` 视图和旧 artifact 回填；`00000000000006_source_kind_check` 修复 active_model 分析输入；
  `00000000000005_aoe_strategy_bundle` 增加资源 kind。成功 cosim 结果同时写普通数据集并返回 `datasetId`，
  前端可跳转统一结果工作台。
- 本轮验证：AOE 资源/绑定/执行/多结果/TIME/fault/侧车清理/引擎错误分类 7 项与校验器规则 6 项、错误族分类单测 1 项、策略工具行为 1 项、迁移 up/down/回填 1 项、HELICS 真实发行旅程 4 个测试目标/24 项（含资源快照 21 项）、确定性 cosim 28 项、
  受管工作流 23 项、重试 10 项、脚本修复 9 项、研究配置 14 项、结果/分析/会话/空库 schema 22 项通过；前端 320 项与生产
  构建通过，全目标 Clippy 通过。
- 与计划差异：启用策略时要求用户先把 `solution.control_mode` 显式设为 `TIME`，未实现“未覆盖时由服务端
  自动写入 TIME 覆盖”的 UX；当前行为安全失败并返回 `strategy_requires_time_mode`。
- 真实 HELICS 发行旅程已通过：使用当前 eig-rs 源码重建的 release `psa-helics-federate`
  （SHA-256 `bdf9c9a0...`）执行 `scripts/test-helics-release`，`helics_process_engine` 1 项、
  `helics_release_cases` 两案例 project/validate/run/replay 1 项、`helics_resources` 21 项、
  `helics_workflow` 1 项全部通过。`helics_workflow` 改为在 compose 返回前捕获私有组合案例，避免成功终态清理
  后误读 work tree。
- 真实引擎 AOE 门禁已通过：`scripts/test-aoe-strategy-release` 使用真实 `.env` 的 `TENSOREVAL_BIN`
  （SHA-256 `e8611f6b...`）运行两个 sparrowzz 案例，核对 `strategy_summary`、`strategy_step`、loadbus
  电压、扫描/命令计数与 Snappy Parquet，并写入 `target/release-integration/aoe-strategy-report.json`；
  `scripts/test-release-engine` 已纳入该测试。
- 本轮回归修复：上传 schema 推断不再把没有任何已知列重叠的可选 Data 合同（如
  `monte_carlo_multipliers`）当作候选证据；拓扑求解器自动切换只作用于 `static_power_flow_*`，不再把
  `qsts_radial` 跨族改写为 `static_power_flow_newton`。Playwright 34/34 通过并生成完整成功路由证据；
  `./scripts/check-functional-coverage --require-pr` 为 32/32 目录条目、431/431 功能证据、376/376
  公共合同、100%。`upload_batches` 19/19、`data_resources` 30/30、`model_imports` 4/4、
  `study_configurations` 14/14、`study_planning` 4/4 与新增策略单测 2/2 通过；fmt/clippy 通过。
  完整 `cargo test --features e2e-test --no-fail-fast` 的 60 个测试目标中 59 个通过，仅
  `engine_resources` 的 5 个 bundle manifest 非法样例导入性断言失败。
- V5 dataset-pair 比较：迁移 `00000000000008_comparison_dataset_pair` 扩展 `run_comparisons`；
  `ComparisonService::compare_datasets` 校验同会话、存活、同名结果并复用兼容性/分析链路；`compare_simulations`
  接受 run pair 或 dataset pair，混用/缺失返回 `comparison_targets_invalid`；比较消息和 DTO 同时携带 run/dataset
  ID，前端比较卡/详情按类型展示。迁移 up/down、dataset-pair 服务/API、工具目标校验与比较卡渲染回归通过；
  前端 61 文件/324 项与生产构建通过；PR 功能门禁为 436/436 功能证据、381/381 公共合同、100%。
- HELICS Agent 发现：新增只读 `list_cosim_studies` 与 `list_cosim_runs`，刷新后可按会话发现最新研究、
  运行状态和已发布 `datasetId`；工具总数 36。cosim 结果图表继续复用 `DatasetWorkbench`。
- HELICS 运行删除：迁移 `00000000000009_cosim_run_deletion` 为 `cosim_runs` 增加 tombstone，并新增
  删除预览表；终态运行经 5 分钟影响 token 删除，释放结果/旧 cosim 审计结果/冻结输入 artifact，
  tombstone `result_datasets` 与运行并清理私有工作目录。queued/running 返回 `run_busy`，被分析使用返回
  `result_busy`；会话删除统计和清理只计入未删除联仿运行，避免重复释放。前端运行卡提供影响预览与确认删除。
  迁移 up/down、10 项联仿运行、会话删除、前端删除确认和 Playwright 删除路由证据通过。
- V5 最终复验：Playwright 34/34；PR 功能门禁 436/436 功能证据、381/381 公共合同、100%；前端 61 文件/
  324 项 Vitest 与生产构建通过；完整后端 60 个测试目标中 59 个通过。V5 功能范围（AOE 策略、HELICS 结果
  数据集、dataset-pair 比较、研究与运行发现、终态运行删除）已关闭。
- 未完成：上述 `engine_resources` 失败源于当前 loader 为使阻塞中的上游 projection catalog 全部可见而保留
  `importable=true`，不能据此宣布全仓门禁通过。

## 2026-12-02 V5 未推送提交审查修复

- 联仿单结果/整次运行删除在同一事务清空审计 artifact 外键并保留 hash 与 dataset 血缘，真实 GC、共享 blob
  生存和后续会话删除回归通过。数据修复迁移 `00000000000010_cosim_audit_cleanup` 清理历史已删除引用，
  不重复释放引用或改变存活结果，解除旧 tombstone 对启动 GC 的阻塞。
- HELICS 数据集比较使用运行所属冻结快照的完整复合主键（含 tick/phase），比较前有界验证双侧唯一性。
  真实 Parquet 缺少单位/物理 nullable 更宽时，只在比较快照中恢复冻结语义；显式单位冲突、不同快照单位漂移、
  缺失合同和重复键仍失败关闭。真实 ProcessEngine 验证同一组三相数据仅有三行零差值，乱序候选只改变 B 相时
  仅对应 B 相电压差值为 +5 V；该回归已接入 `scripts/test-release-engine`。
- AOE 脚本再次运行保留输入类型，按 canonical hash 解包并生成 `strategy_dir`/`enabled` Parquet；普通脚本不把
  策略 ZIP 当作 DataFrame。策略读取/绑定限制当前会话，绑定/解绑后更新原 durable 配置卡和 SSE revision。
  策略预览的 ZIP 按响应文件名实际保存，下载失败可见。
- 本轮验证：Rust fmt、全 target/all feature 零警告 Clippy；前端 61 文件/326 项 Vitest、生产构建；
  Playwright 34/34；PR 功能门禁 32/32 条目、436/436 功能证据、381/381 公共合同、100%。
  最终比较定向测试为默认 6/6、真实 ProcessEngine `release-test` 7/7（无 ignored）；迁移 4/4，删除与
  AOE 定向回归通过。独立复审发现的物理 metadata 兼容问题已补充红绿回归并复审关闭。
- 未过滤完整后端执行为 636 通过、5 失败，仅 `engine_resources` 目标失败；随后最终比较回归再次通过。
  五项失败与本轮开始前记录一致，本轮未放宽资源 loader 合同，不能据此宣布全仓或候选发布全绿：
  `bundle_manifest_rejects_duplicate_missing_unsafe_and_hash_mismatch_files`、
  `bundle_manifest_rejects_symlinked_files_without_blocking_other_cases`、
  `bundle_manifest_without_a_dss_source_is_not_importable`、
  `rejects_malformed_native_and_managed_result_relationships`、
  `supported_manifest_unknown_fields_are_ignored_but_contract_mismatches_are_invalid`。

## 2026-12-02 Z6–Z8 续修与兼容复核

- 用户更新至当前 V5 后保留原有比较、AOE、统一数据集与删除改动，重新复核原联仿审查问题。
- 旧成功结果首次受控迁入 CAS 时，在同一事务创建普通数据集并回填审计指针，共享一份引用；新增迁移
  `00000000000011_cosim_legacy_datasets` 补齐已经迁入 CAS 的旧结果索引，不重复持有或释放。
- 启动恢复、运行删除与会话删除全局检查历史共享目录的其他存活持有者；失败或中断运行的清理不再删除
  其他成功运行的文件，最后持有者明确删除后才回收。新运行继续使用独占随机目录。
- 新运行接受时拒绝已删除模型；已删除运行 tombstone 的冻结 JSON 不再计入 Data 删除影响的持有数量。
- 真实旧 schema、CAS 收养/普通结果读取、删除/GC、跨用户共享目录等回归已通过；本轮定向测试 31/31，
  定向严格 Clippy 通过，独立复审未发现剩余严重或重要问题。
- 当前前端 326/326、生产构建、Playwright 34/34；PR 功能追溯门禁为 32/32 条目、436/436 功能证据、
  381/381 公共合同。最终完整后端 645 通过、5 项既有资源加载器失败（名称和原因同上），未新增其他失败。
- 引擎已统一所选变体的投影/校验/运行微网闭包，严格检查 PCC 三相端子、接地成员和公共校验；精确识别合成代理，
  保留用户同前缀零/非零负荷。完整验证还修复 QSTS broker 未检查相邻端口导致的真实启动失败，确定性回归三项通过。
- 基于 eig-rs `58d18f099` 加工作区修复重建的独立测试引擎 SHA-256 为
  `6dc5fae505f17f501c1c5acaae85ade83a793f52dde2e46aa1567d72ed963329`。以该二进制重跑
  `scripts/test-helics-release` 四目标 24/24，通过当前资源、确认 PCC/阻抗、单微网曲线、四类结果发布和两个案例重放；
  eig-rs 完整原生回归 283/283，通过共享文档布局和只读重定位/篡改检查；两仓严格 Clippy 均通过。
- 全发布案例 discovered=executed=passed=2，failed=not_run=0；技术验证通过，正式 `publishable=false`。
  本轮未替换正式包、未执行真实 LLM，也未将五项既存资源加载器失败记成通过。
- 本次保留上述应用修复并补充提交复核：会话删除的共享目录持有者查询移入即时事务，避免两个会话并发删除时
  均跳过最后目录清理；新增确定性事务屏障回归，修复前失败、修复后通过，独立复审已确认关闭。
- 本次完整 `cargo test --features e2e-test --no-fail-fast` 为 659 通过、5 失败、0 ignored，失败仍仅为
  上节列明的五项既有 `engine_resources` 用例；联仿运行/执行、迁移、数据资源与会话删除五目标共 63 项通过。
  全仓 Rust 格式检查与全 target/all feature 严格 Clippy 通过；PR 功能证据 436/436、公共合同 381/381。
  本次未改前端或重跑真实引擎/LLM 发布旅程，不将这些历史证据计作新增通过。

## 2026-12-02 AOE 当前文档合同同步

- 对齐当前只读 sparrowzz AOE 文档和 catalog。包使用唯一 `psa.aoe.strategy.bundle`、`schema_version=1`、
  `policy_version=1`；case 可省略，模型按声明顺序加载，支持安全根/嵌套 CSV 路径。旧 schema、未知字段、URI、
  哈希不符和非 command 显式 delay（包括 0）拒绝。生成包不再伪造 case；发布和受控读取使用一致的路径归一化。
- `study_facades` 严格要求版本 2，拒绝版本 1 和未知版本；不能把 AOE 包格式版本 1 与 catalog 版本混为一谈。
  `conditional_unavailable` 的根、when/unless/anyEnabledRow 均拒绝未知字段，输入/布尔列引用校验后执行例外。
  当前服务由稳定 ZIP 资源物化单行 enabled=true，不接收任意 strategy 表、URL 或服务器根。
- 研究支持 TIME/STATIC/EVENT，OFF/缺省拒绝；启用策略时允许 fault/trace 组合。summary/step/audit 要求启用策略，
  source 单独可选，无策略时发布有类型的空表；解绑只清除三项运行时侧车。实际结果 schema 和 UI 已同步。
- Agent bundle 升为 `v5.1.0`，AOE skill 为 `1.1.0`，system/index/skill hash 已重新计算并校验。工具权限保持当前
  单策略稳定资源 ID 入口；多包 UI、远程来源、显式根、Rust 检查点和 projected stream 不记为本轮产品交付。
- 真实 `scripts/test-aoe-strategy-release` 已通过 1 项测试/7 次 ProcessEngine 执行，保留原始电压、扫描与动作断言，
  新增 audit/source、STATIC/EVENT、fault+trace 及 pending→canceled 命令身份验证。报告保存于
  `target/release-integration/aoe-strategy-report.json`（schemaVersion 2），记录实际二进制、文档、catalog、脚本和策略树 hash。
  实际配置二进制 SHA-256 为 `1eac194a0f695be0563b8e86e0e4643e9bad97bfb16143994ab4ce9402a33c9c`；
  不把它声明为本轮最新源码重建，也未替换正式二进制或修改上游资源树。
- 本轮前端 327/327 与构建、Playwright 34/34、全 target/all feature Clippy、PR 功能证据 436/436 与
  公共合同 381/381 通过。策略包 7/7、研究 9/9、条件解析 3/3、当前真实资源树与目录发布/拒绝回归通过。
  独立复审提出的归档路径、严格版本和未知字段问题均已补红绿回归并关闭。
- 全仓 Rust 格式检查仍报告本轮开始前已存在的 `cosim_runs.rs`、`cosim_runtime.rs`、`migrations.rs` 测试格式差异；
  保留原改动，本轮相关 Rust 文件的 scoped rustfmt 检查通过。最终完整后端为 658 通过、5 失败、0 ignored，
  仍受上文同五项既有 `engine_resources` 失败阻塞，
  不宣称全仓或候选发布全绿。更新配置中的 bundle 版本并重启后加载当前不可变 snapshot；旧策略包需重新发布新资源。

## 2026-12-02 HELICS 当前文档同步复核

- 复核当前 `sparrowzz/dss/docs` 更新：QSTS、原生 HELICS 3.7.1、Parquet 及 project/run/replay 已标为可用；
  `psa-helics-parquet-v1`、案例 schema 和稳定 section ID 未变，现有双根加载/不可变发布机制可直接读取新内容。
  服务重启后新研究使用新快照，已有运行继续保留其冻结身份；文档更新不增加 Agent 工具权限。
- 输入说明补齐 `editable`/`template_only`/`empty_only`、所选变体的完整 tick 网格、PCC 身份及三相/接地边界。
  这些与现有受控配置和 adapter 一致；结果比较继续使用冻结合同的完整 tick/phase 复合键。
- 文档的“至少选择一类结果”不能解释为任意单表可运行：当前引擎 `parse_selection` 和应用均要求
  `bus_voltage`、`pcc_exchange`、`coupling_status`、`summary` 四类，只有 `event` 可取消。本轮保留该实际边界。
- 在待提交快照上复验 71 项迁移/删除/策略/比较/工具行为及完整 Rust 格式检查通过；更新后的真实资源加载与
  HELICS 快照回归 21/21、真实 one-MG project/validate/run 1/1 通过。本轮未重跑全案例 replay 或真实 LLM。
  文档 manifest SHA-256 为 `8aeb5fd9b71a5eab4a1fa8e3155d4e48d17ce5f9ae0ec39a51b0a9ae8c438450`，本次使用的本地 release 二进制 SHA-256 为
  `bdf9c9a04da6ff3a5b2bb13d5860db93df160adedcc0eba2f5f21a964bf1740b`；不将本次验证解释为最新引擎源码重建或全仓发布门禁通过。

## 2026-12-02 HELICS/AOE 验收收尾与案例导入校验恢复

- 修复案例加载器把 `importable` 固定为 true 的回归。有文件、哈希、来源或投影合同诊断时标记不可导入，
  列表、详情和 Agent 仍可发现案例及诊断；应用现有的 `is_modelizable` 检查拒绝导入。
  原五项资源加载器测试已先复现失败、修复后通过，独立复审确认无需修改发布器或导入权限边界。
- 保留真实资源树的严格断言，并补充案例数量与 profile 诊断。当前发现 202 个案例，192 个资源合同可导入，
  10 个不可导入：`dss_dynamic_plan_v1` 与当前目标门面的输入/结果合同不匹配影响 7 个案例；
  另 3 个案例使用 `dss_dynamic_plan_v14`，当前加载器尚未解析目录的 `profileAliases`。
  这不是 192 个案例已通过真实 projector 的声明，当前 binary/snapshot 的全案例执行仍需单独验收。
  完整清单和目录 hash 保存于 `target/release-integration/resource-contract-report.json`。
- 当前普通案例库的动态投影兼容性门禁仍失败。原先五项回归修复后，完整后端为 663 通过、1 失败、0 ignored，
  唯一失败为 `current_eig_rs_tree_is_accepted_without_commit_hash_or_exact_example_count`；不跳过该检查。
  全仓格式、全 target/all feature 严格 Clippy 与 PR 功能追溯 436/436、公共合同 381/381 通过。
- 本次重新运行真实 HELICS 四目标 24/24：one-MG 进程边界、真实资源快照、确认/组合/结果发布，以及两个发布案例
  的 project/validate/run/replay 均通过。所用现有测试二进制 SHA-256 为
  `ce468dd8d2b4a79c4bddb85a979614231cffdb6a4fd072634e1138aa19b745da`，本次没有重建或替换正式发行包。
- 本次真实 AOE 门禁通过 1 项测试/7 次执行，覆盖只读/写控制、TIME/STATIC/EVENT、audit/source 及 fault+trace；
  结果身份保存于 `target/release-integration/aoe-strategy-report.json`。本轮未改前端，未重跑浏览器或真实 LLM 旅程。
- 清理集成测试设计中 AOE fault/trace 拒绝和 HELICS 应用执行链路尚未实现的旧说明；应用内 replay、HELICS 绑定
  AOE、多策略包/远程来源等扩展仍不记为本轮交付，正式发布与真实 LLM 验收仍独立进行。

## 2026-12-02 动态投影合同兼容与严格门禁恢复

- 按当前上游目录可执行校验器补齐旧动态 profile 的明确 30 输入/16 结果前缀，以及 `profileAliases` 的
  `current_facade` 展开；普通 profile 继续完整匹配当前门面。尾部扩展必须逐字段等于门面输入尾部，
  唯一末尾 diagnostic 后移，别名采用完整当前结果和映射。base 与别名分别冻结自己的合同。
- 别名依赖通过有界队列解析，未知字段、错误扩展、禁用/无效 base 和循环均失败关闭；结构或 ID 冲突拒绝目录。
  profile ID 是目录查找身份，允许连字符，函数和输出变量仍按 RSS 符号验证。
- 独立复审发现原有输出位置/身份校验缺口，已补红绿回归并修复：`facade_input` 的 id、顺序和有序输入一致，
  防止把实际投影表绑定到错误名称。最终复审无剩余严重或重要问题。
- 静态资源合同检查恢复为 202/202 可导入、0 诊断案例；真实 ProcessEngine 门禁也为 202/202 投影成功、
  0 失败，七个被引用 profile 的代表研究全部运行成功。旧动态 31 输出与 V14 36 输出均按数量、顺序、类型和单位验证。
  当前 snapshot 为 `ers_a5265f4fa3407ddcc368c891d7e6777e`，所用配置二进制 SHA-256 为
  `1eac194a0f695be0563b8e86e0e4643e9bad97bfb16143994ab4ce9402a33c9c`；本轮没有重建或替换正式引擎包。
- 报告为 `target/release-integration/projection-compat-engine-report.json`，当前资源合同摘要为
  `target/release-integration/resource-contract-report.json`；上一轮失败摘要保留为
  `resource-contract-report-before-projection-compat.json`。192/202 与 10 个不可导入的旧阻塞已经关闭。
- 最终完整后端 `672` 通过、0 失败、0 ignored；兼容测试 8/8、资源 40/40、案例导入 10/10、上传 19/19。
  全仓格式、全 target/all feature 严格 Clippy、PR 功能追溯 436/436、公共合同 381/381 通过。
  本轮未改前端、未重跑浏览器、真实 LLM 或 HELICS/AOE 独立门禁；上轮 HELICS 24/24 和 AOE 七次通过仍是此前记录。
- 本次关闭资源加载与实际 projector 门禁，不把每 profile 代表运行等同于 202 个案例的真实 LLM 全链路。
  当前候选的真实 LLM、正式包发布及尚未接入的产品扩展仍分别验收。

## 2026-12-03 psa-helics 收尾合同复核

- 对照 `../eig-rs/psa-helics` 收尾文档与提交 `ff6d399e3110`。协议仍为
  `psa-helics-parquet-v1`、案例 schema 为 `psa-helics.case/1`，共享文档/稳定章节与五类 QSTS 结果合同未变；
  不需要公共 DTO、数据库或前端接口迁移。上游收尾文档仍区分技术验证与正式包可发布状态。
- 本项目原先按大小写精确匹配母线 ID，既会拒绝 ASCII 大小写等价的合法身份，也会接受等价 ID 的重复行。
  现仅归一化母线比较键，保持原 PCC 配置与已发布模型字节不变；新测试分别覆盖配网/微网、确认和重复拒绝，
  先复现两项业务失败，再验证修复通过。修正 `.env.example` 的独立 `psa-helics-federate` 路径示例。
- 新增真实 `uppercase_model_bus_ids_compose_run_and_publish_results`，只把两个网络模型的 `bus.id` 改为大写，
  其它引用保持原值，并复用原工作流的 PCC 重接、阻抗、曲线、四类结果和读取断言；原工作流仍单独保留。
- 独立复核及真实运行发现上游尚未关闭的 compose 缺口：named override 路径已恢复模板母线拼写，
  `cosim compose` 却直接读取 owned 网络表，以区分大小写的 `network_is_prefixed` 识别网络；
  大写 `DN/`、`MG1/` 被误判为原始模型，进入重复派生。实际失败为 `helics_input_error` / `case_input_invalid`，
  内层 `qsts_source_invalid` 报“表 name 中找不到待设置的 dn/reg1a”。另据代码检查，PCC 参数的
  `compose_bus` 仍使用区分大小写的 `strip_prefix`；此第二种输入尚未单独实测，不能把 named 测试作为其证据。
- 最小完整修复属于上游 compose 物化边界：统一已投影判别、PCC 参数与求解器使用的母线身份，保留重复、未知
  身份及外键校验。本项目不复制引擎的私有 Parquet 规范化规则，也不改走 named override 绕过确认后的 compose。
  本轮没有改写上游源码、资源树或正式安装包；本项目保留比较键修复和真实失败回归，继续暴露上游阻塞。
- 本次使用独立复制的新引擎及其相邻运行库，二进制 SHA-256 为
  `a4f7f1951c0720bbde76f339e36614701c991dc3af256a3869207e671cc7022b`。完整后端 `674` 通过、0 失败、0 ignored，
  相关配置/运行/资源回归 49 项通过；格式、全 target/all feature 严格 Clippy 和 PR 功能追溯通过。
  真实 HELICS 发行旅程为 24 通过、1 失败，唯一失败为上述大写模型工作流；
  不跳过或反转该断言，不宣称最新源码应用闭环已全绿。
- 证据报告为 `target/release-integration/helics-final-alignment-report.json`，记录当前上游文件 hash、
  实际二进制/运行库身份和 compose 诊断。当前候选继续受该外部接口不一致阻塞，真实 LLM 与正式发布仍独立验收。

## Current release

V4 已直接替换未上线的旧版本。当前产品合同是模型版本、独立 Data/Struct 资源、目录驱动研究配置、确认后受管
生成/执行/修正，以及可再次运行和删除的脚本结果；数据库只支持空库初始化，不存在旧协议兼容层。

| Area | Status | Evidence |
|---|---|---|
| 固定用户与隔离 | complete | Argon2id、HttpOnly Cookie、跨用户 404、SSE 撤销 |
| 统一上传 | complete | DSS/ZIP/CSV/Excel/Parquet/案例的可恢复候选、解析设置/用途确认、model/resource 双发布、部分成功重试与确认幂等 |
| 独立数据资源 | complete | 会话唯一 alias、原文件/规范 Parquet、Struct 覆盖预览、重新上传替换、删除影响、结果提升和分析输入 |
| 草稿与版本 | complete | expected revision、整表覆盖、显式发布/激活、影响预览删除 |
| 案例库 | complete | 当前snapshot的214案例资源合同及真实ProcessEngine投影通过，8种profile代表运行通过；有序阶段结果选择已修复，真实LLM长测独立验收 |
| 脚本与运行 | complete | 受管 Agent 脚本已实现候选持久化、直接执行、自动修正和冻结结果合同；所有生产 tensoreval 调用默认运行到完成，普通运行与工作流可由用户取消并终止进程组；两者共用脱敏日志/失败分析器，失败进度卡可恢复展示诊断；成功脚本单次运行读取最新所需输入，失败脚本可比较输入后派生“重新尝试”，手写/上传脚本开放结果合同且不修正；终态 run 支持影响预览和原子删除 |
| 结果与派生 | complete | 单结果删除、active 模型/结果/本地数据混合分析、完整 RSS 与冻结输入详情、用户配置图表、比较和 tombstone 血缘；跨 active 版本结果失败关闭，图表冻结来源快照与自己的 Plot Data |
| 前端 | complete | 三列/窄屏、模型详细说明先于研究配置卡、配置卡按浏览器会话记忆收起状态且错误自动展开、Struct 参数显示只读模板身份与本次运行覆盖、运行摘要与失败原因/耗时/全结果选择、排队/运行中取消入口及中性“已取消”终态、普通运行与研究工作流共用失败诊断面板、成功研究的脚本/运行结果成果归组与脚本锚定、pending-only 轮询、结果数据表、用户配置图表工作台、active/draft/历史模型表只读工作台、登录用户菜单 |
| Agent bundle | complete | V5 `v5.2.1`、6 个按需 skill（含 `study-planning@1.7.0`、`aoe-strategy@1.2.1`）、36 个受控工具；DeepSeek/百炼 provider；结果分析可读取有界实际数据并直接生成 RSS，普通仿真脚本仍由隔离 ScriptAuthor/固定入口管理；发布、研究结果修改与最终确认权限保持原边界 |
| 发布门禁 | not fully verified | 12月11日214案例投影、8类profile和完整真实引擎43项通过，AOE格式差异已关闭；HELICS、真实LLM、正式包和部署独立验收 |

## 2026-12-04 Normal 门面合同修复

- 配置 `prepare/select_facade` 删除拓扑强制切换；旧研究 `plan` 也保留显式 Newton/辐射状偏好，仅 `auto` 使用拓扑推荐。
  单电源连通辐射状网明确 Newton、无电源拓扑明确辐射状及通用 `ds_pf` 均保留选择，由引擎继续校验物理适用性。
- 门面新增可选 `ignoredParameters`（输入 ID → Struct 字段数组），校验存在性、Struct 种类、字段唯一性及服务 selector
  冲突，非空声明计入合同 hash；旧快照缺省为空且空值不输出。固定潮流门面声明忽略 `para.algorithm`，卡片双条件
  标为 `never`，保存其他参数或伪造该字段时恢复源基线，确认冻结保留原值；普通资源不变。
- 测试目录仅增量加入 `ds_pf`、三值大小写敏感 `algorithm` 与固定门面忽略声明；覆盖真实加载、Normal/current_injection
  检索、服务配置/切换/旧规划、隐藏字段保护、来源继承及用户显式设置/省略后的冻结行为。显式偏好的门面不可用时返回澄清，
  即使仅剩另一算法的唯一候选也不替换；保留 `auto` 的唯一候选行为。
- 验证：三项后端聚焦目标 67/67；完整 `cargo test --locked --offline --features e2e-test --no-fail-fast`
  为 681 通过、0 失败、0 忽略（64 个结果目标）；所有 target/feature 的严格 Clippy 通过。两项 Agent 回归原先错误期待
  Newton 请求后的辐射状标题，已改为 Newton 标题并校验持久配置卡的门面 ID/函数，完整 Agent 目标 21/21 及最终全量复验通过。
  PR 功能追溯为 32/32 条目、436/436 功能证据、381/381 公共合同、100%，新前端参数行为也已登记。
- 使用显式关闭默认 features、启用 DSA/MUMPS/AOE 的新构建真实 CLI，核对通用默认/normal/current_injection/Newton、
  两个固定门面忽略冲突算法参数、DSS settings 继承与显式 Normal 覆盖的八组实际方法；Parquet 输出和错误方法负对照均通过。

## 2026-12-09 Normal 三算法门面配置审计与修复

- 审计时发现的机器目录缺口已修复：`functions.json` 登记 `ds_qsts` 的 33/34 参数，`study_facades.json`
  登记 `id=qsts`、`family=qsts`，复用固定 QSTS 的完整输入、结果、投影及故障/轨迹/策略条件。
  固定静态与固定 QSTS 均通过 `ignoredParameters` 声明忽略 `para.algorithm`。
- 通用 PF/QSTS 与 execution/sequence 的算法卡已同步 `normal|current_injection|radial|newton`、
  `caseInsensitive=true`；算法去除首尾空白并忽略 ASCII 大小写，通用入口缺省 Normal，实际
  `summary.method` 为 `current_injection`。Normal/Newton 需要 Native 稀疏后端。
- DSS solver 卡已同步 `normal|radial|newton`，忽略 ASCII 大小写但不去除首尾空白，默认保持省略。
  normal/radial 固定算法并拒绝冲突，旧 newton 为兼容矩阵路由；无 solver 且显式 algorithm=radial 时
  走辐射状，其余按显式算法、DSS 源设置、Normal 默认值依次选择，不能默认补 newton。
- 当前 Agent bundle 为 `v5.2.0`，研究规划与 AOE 策略 skill 分别为 `1.7.0`、`1.2.0`；哈希链已同步。
- 消费端本轮同步目录 fixture、算法枚举验证的空白归一化、固定 QSTS 参数隐藏、通用 QSTS 策略绑定、
  冻结输入与轨迹处理，以及 Agent v5 技能/manifest 和前端运行标题。详见[引擎算法与产品配置对照](engine-solver-configuration.md)。
- Normal合同修复阶段的引擎机器目录验证为33个DSA函数、20个门面、202个bundle、0个完整性诊断，96项Python测试通过；随后案例扩展至208，见下节。
  该结果不代替消费端全量测试、真实服务和发布验证；具体新增消费端验证以本轮实际命令报告为准。
- 本轮验证：Agent／投影兼容／目录／配置／外部进程／工作区六个后端目标共 115 项复验通过，Clippy 通过；前端 61 个文件、345 项测试及生产构建通过，功能追溯通过。
  后端全量首轮为 669 项通过、15 项失败，失败的五个目标均已完成最新复验。旧测试夹具假设与人工列名冲突已修正并保留失效检查；外部进程的临时 `Text file busy` 通过串行复验排除。
- 运行中的旧 snapshot 不热更新，需以匹配 binary 和资源树重启服务、完成 probe 与目录校验后发布新 snapshot；
  既有配置/运行继续保存冻结合同。未运行的服务重启、真实 LLM/引擎发布 lane 或全量回归均不记为通过。
  上方 2026-12-04 三值合同结论保留为历史验证记录。

## 2026-12-09 官方案例扩展与文档同步

- 当前eig-rs／Sparrowzz官方清单为208个已发布bundle、64个未支持独立入口、576个模型片段，
  固定上游提交仍为 `3b208397160213cae4a9e2d0a7d1aa3528ce26e1`。
- 新增 `Examples/CIM/IEEE13_CDPSM.dss`、北美低压网 `Master.dss`／`SecPar.dss`，三例均使用
  `dss_execution`，冻结 `solver=newton, algorithm=newton, line_model=exact`。CIM两阶段各57个
  原生节点；低压网各1170节点、420个变压器物理相端口。原生数值及原位／改名搬移均通过。
- 同日新增原样 `SnapShot_wattvar.dss` 的显式Snapshot，沿用 `dss_static_newton_v1`／`ds_newton_raphson_pf`。
  原始点及十二个VARMAX变体的静态／执行计划双入口数值门禁通过，最大复电压误差 `8.39e-8`，
  原位／改名搬移输出一致；单成员VARAVAL及新QSTS保持拒绝。
- 同日新增Civanlar原始无Solve模型：`project_dss_snapshot_execution_plan`／`dss_snapshot_execution`
  复用40表 `ds_execution_plan`，同会话裸Solve保留三条联络线断开；显式模式切换反例全闭合。
  51节点、114线路相端口、源／损耗及16控制终态均通过原生门禁，真实Normal来自状态API。
- 同日新增原始ExpControl完整五段，各86400步；432000时点V/I/PQ与25最终节点、源／损耗通过原生门禁。
  复用 `dss_execution`／40表门面，Newton／exact，原位及改名搬移一致。单相动态限单PV相对中性点、
  Daily／Static及固定续算步长；PreferQ、电流限幅、零Qmax和其他调度组合仍拒绝。
- 引擎已修复初始开关后的声明排序及无单位纯序分量LineCode的有效线路快照关联；同目标布局／Like
  后写、未支持引用和复杂快照组合仍按明确边界拒绝。IEEE9500原生不收敛且PSA有导线参数诊断，
  四个DOC入口仍被Relay BatchEdit阻断，不计入本次发布。
- 本轮上游证据为208个运行时投影启用、0禁用，98项目录校验测试通过；PSA参考清单为485个case、
  823张受管理CSV输出表（另有432000行带SHA二进制轨迹）。本次zjudss仅同步文档，没有重启服务或执行208案例的ProcessEngine／真实LLM门禁。
  既有202案例的zjudss报告继续作为历史证据；新snapshot接收须重新生成实际发布报告。
- 文档复核确认人工长测自动套件仍采用六个历史目标，缺少 `ds_execution_plan`、`ds_radial_pf` 和
  `ds_study_sequence` 提示词映射；其发现阶段在筛选前拒绝未知目标。已记录该限制并补当前人工提示词，
  未修改套件或记为208案例长测通过。
- 入口、物理端口范围及部署前提见[引擎配置对照](engine-solver-configuration.md#官方案例资源与导入边界)。

## 2026-12-10 新案例消费端同步与真实投影验收

- 只读核对当前 sparrowzz `f699680` 的208个bundle，20个研究门面均启用；案例由启动snapshot动态发现，
  不复制到本仓库，也不固定接收数量。新增6例为CIM、北美低压网Master／SecPar、单PV Watt-Var、Civanlar及ExpControl。
- 本项目真实 `release_engine_cases` 已完成208/208投影、0失败、0不可导入，逐例校验有序Model／Data／Struct／diagnostic
  Parquet合同；8种被引用profile的代表研究全部成功，包含新增 `dss_snapshot_execution`。
  snapshot为 `ers_c4b8addb19f71bcdd419cb4a3d09f33f`，binary SHA-256为
  `2e5f961a3f17d6221e9326ff19039a694a896b37810cc70762c508c59bcbb4c3`；报告为 `target/release-integration/engine-report.json`。
- 实际使用 `../eig-rs/target/psa-full-regression-cache-20261204/release/tensoreval`（本机12月10日构建），
  通过 `TENSOREVAL_BIN` 显式覆盖；当前本机 `.env` 所写 `../eig-rs/target/release/tensoreval` 不存在，
  未静默修改配置或替换正式binary。服务启用前须配置可用且匹配的binary并重启，运行中的旧snapshot不热更新。
- 自动全案例长测新增 `ds_execution_plan`、`ds_radial_pf`、`ds_study_sequence` 提示词，覆盖当前6种目标入口，
  并保留3个历史执行计划入口。测试手册与功能目录同步；保留案例算法／线路模型、完整输入及序列状态传递。
  明确仅 `disposition=diagnostic` 排除，`projection_diagnostic`／`sequence_diagnostic` 当前均为必需门面输入。
- 现有Agent包在导入测试启动前报 `agent_system_hash_mismatch`；核对发现上一提交的system和6个skill哈希均不匹配
  当前文件。仅重算skill→index→manifest哈希链，保留 `v5.2.0`、Prompt内容和工具权限，恢复严格启动校验。
- 验证：资源加载45项、投影兼容8项、手册提示词／报告8项通过；前端61文件／345项与生产构建通过。
  PR功能追溯为32/32条目、436/436证据、381/381公共合同、100%；案例导入10项与Agent知识8项通过。
- 完整 `cargo test --locked --offline --features e2e-test --no-fail-fast` 为680通过、4失败、0忽略（64个结果目标）。
  `adapters::helics::process::tests::cancelled_run_kills_process_group` 在沙箱进程回收超时，
  `e2e_server_uses_temp_db_and_data_dir` 因本机监听EPERM失败；两项均在允许正常本机进程／端口后精确复验通过。
  另外两项既有研究配置断言仍失败：`fixed_facade_ignored_algorithm_is_hidden_preserved_and_frozen_from_template`、
  `generic_algorithm_inherits_source_and_freezes_private_override_or_removal`，实际Struct JSON多出可选字段的null值，
  与测试期望不一致。本轮未修改其实现或放宽断言；测试日志为 `/tmp/zjudss-sparrowzz-backend-tests.log`。
- 既有检查问题：rustfmt在13个既有Rust文件中报告格式差异；严格Clippy在
  `backend/src/application/execution_input_tree.rs:366/367/392` 报 `collapsible_if` 与两处 `match_result_ok`。
  本轮未改写无关Rust源码，不能据此宣布全仓质量门禁全绿。
- 独立复核未发现阻断新增6例同步的问题；另发现既有7个序列案例的配置缺口：结果未按实际stage展开，
  Data型 `sequence_request` 未随配置选择重建（如IEEE_519实际六个harmonic结果与默认三个族模板不一致）。
  新提示词使长测能够报告此问题，本轮未扩展序列研究生产实现；受管全链路仍须修复并单独验收。
- 本轮未重启现有服务、部署或执行208案例真实LLM自然语言长测；208/208投影与每profile代表运行不等同于该长测。

## Runtime contracts

- 后端 Cargo package 与 library crate 均为 `zjudss`；`backend/` 只是仓库目录名，Rust 调用点使用
  `zjudss::`。
- Agent bundle：`v5.2.1`，目录 `backend/resources/agent/v5`；研究规划 skill 为 `study-planning@1.7.0`，结果分析 skill 为 `result-analysis@1.3.0`，比较 skill 为 `comparison@1.2.0`，AOE 策略 skill 为 `aoe-strategy@1.2.1`。
- LLM provider：缺省为 DeepSeek；也可通过 `LLM_PROVIDER=bailian`、显式模型、同地域 API Key 和 OpenAI-compatible endpoint 使用百炼。两者共用同一 Agent、工具和 ScriptAuthor 合同。
- HELICS engine contract：`psa-helics-parquet-v1`。配置 `PSA_HELICS_BIN` 时启动预检
  `capabilities --json` 与 `cosim contract --json`，对已发布 QSTS 案例执行 project + 全部命名 Parquet validate + 实际 run，再加载
  `SPARROWZZ_DIR/dss/docs` 的 HELICS 文档/catalog 与 `SPARROWZZ_DIR/dss/helics` 案例并发布独立不可变快照；未配置时 HELICS 不可用，
  tensoreval 不受影响。配置路由/前端可冻结和恢复配置；运行、普通结果数据集发布和 Agent 工具已接入。
  HELICS 快照完整复制并 rebase 到 `DATA_DIR/helics-resources/<id>/source/dss/{helics,docs}`，文档只冻结 manifest 声明的文件。
- Engine contract：`tensoreval-parquet-v3`；每次启动从当前 `SPARROWZZ_DIR` 动态发现并验证
  `dss/docs/catalog`（含 case projection schema v2）与 `dss/rssbundle` manifest schema v2/v3，按实际读取字节计算不可变 snapshot 并发布到 DATA_DIR。
- 每次 tensoreval 调用均由统一 adapter 流式排空 stdout/stderr；每流按 `ENGINE_PROCESS_OUTPUT_MAX_BYTES` 保留等额首尾并
  记录完整 hash/总字节数。生产调用没有墙钟执行上限，默认等待引擎完成；运行中和退出后都检查结果数量、单文件/总量、
  普通文件和路径边界；默认单文件上限为 2 GiB、单次执行全部结果上限为 8 GiB，超限结果不会截断或部分发布。实际失败、
  结果监控/安全拒绝或调用 future 被取消时会终止整个进程组并清理未发布目录。
  普通运行与受管工作流提供用户取消；导入、案例投影和派生分析没有用户取消入口，只会因完成、实际失败、结果安全拒绝或服务停止结束。
- 公共合同：100 条唯一 method/path 路由、12 类消息、36 个工具、6 个 skills、9 个上传来源、6 类图表。
- 静态 DSS adapter profile 固定输出 21 张规范 DataFrame；统一上传把其中 20 张网络表作为模型候选，把 `para`
  作为普通 Data resource 候选。其他模型表完全由当前 engine snapshot 的有效 model schema 和实际表头推断。
- 研究配置：`search_study_facades` 按当前 snapshot 返回目录门面、方法差异和禁用诊断，显式函数不会被拓扑改写；
  `prepare_study` 要求当前 Agent 请求先成功检查 workspace，并要求 1..=4000 个 Unicode 字符的模型说明，持久化“详细说明 + 服务端实际标题/配置 ID 页脚”后再持久化 revisioned 配置卡。model 输入仅绑定 active 的实际门面表，Struct/Data 绑定普通资源，
  唯一资源自动绑定且只有真实多资源才要求选择，列映射发布带血缘的新 Parquet 资源。Struct 资源只作为参数模板；用户字段和结果 selector 都不修改长期资源，而是在 workflow 私有 Snappy Parquet 中分类冻结，无来源时从目录默认值建立私有输入；
  `ready_to_confirm` 卡仍可从 UI 或 skill-gated `update_study_results` 修改结果，二者都只递增 revision，最终确认仍只由固定按钮完成；
  确认成功会以同一配置 ID 原位发布 `confirmed` 卡片，Agent 历史按用户、会话和数据库权威状态筛选最新可编辑配置，不会把滞后的
  `study-config` 消息重新解释为当前待确认配置。
  `prepare_confirmation` 重新检查 revision、snapshot、门面 hash、active 模型和资源内容，生成 Task 9 原子事务使用的
  locked contract/input snapshot/private Struct overlays；confirm 公共路由原子创建受管 workflow 与 provisional run，并由无工具 ScriptAuthor 生成候选。generation/repair 都优先取得当前 snapshot 的 RSS 顶层和多结果声明，再附加函数章节；多结果必须使用方括号解构。retry/rerun 只跟随最多 64 层显式 replacement 血缘，拒绝同 alias 冒充、循环和超深链；source-less 输入复用冻结 artifact，旧 snapshot 回退到合并 overrides。候选先经过冻结函数、alias 顺序、精确结果名与多结果解构结构合同检查，再通过统一 adapter 调用 tensoreval；与父候选 hash 相同的 repair 仍记录 attempt 和预算，但不重复执行。非零退出或可修正的结果限制/合同错误最多修正 3 次；监控、路径、配额和基础设施错误立即失败。引擎执行本身无固定超时，工作流取消通过 future cancellation 中止当前进程组。成功仅在全部结果名称、列顺序、逻辑 dtype、实际非空值和可用 unit 元数据满足 Snappy Parquet 结果合同时原子发布。
- 模型表读取：active、准确 draft revision 和历史版本均支持元数据、分页投影与 Parquet 下载；Agent 的 active 查询省略
  `expectedDraft`，draft 查询则必须携带准确 revision。有界等值查询不改变模型生命周期。
- 用户配置图表：固定 API 从仿真/分析 DataFrame 发现标量及最多四层数值 List 分量，服务端校验六类受控配置并编译
  `chart-model-v1`；前端只做确定性 ECharts 映射。预览不写入，保存冻结配置、诊断、来源快照与 Snappy Parquet Plot Data；
  来源 tombstone 后仍可从会话图表页恢复。对话 Agent 没有图表工具，也不产生 ECharts JSON。
- 当前结果自然语言分析：每轮只检查当前用户会话最近 20 条运行，选取最新成功且仍有存活结果的运行，并注入不超过
  64 KiB 的稳定 ID/schema 元数据；每个 dataset 最多 32 列、文本最多 256 个 Unicode 字符且显式标记裁剪。唯一匹配时
  默认只冻结一个 dataset，歧义或影响判断的裁剪必须查询/询问；显式多输入合同保持不变。纯图表请求仍进入结果工作台，
  筛选、聚合、越限和其他派生请求进入 `run_result_analysis`。该工具的审计 `intent` 使用 1 到 1000 字符的直接字符串，
  与 RSS `script`、稳定输入和预期输出合同分离。`read_result_dataset` 只读最多 100 行/32 列且完整成功 JSON 不超过 64 KiB；
  active 模型只接受本次请求已检查的当前 `modelDataframeId`，检查后激活切换返回 `active_model_changed`；与 dataset 混用时 dataset
  必须唯一归属于同一 active 版本，共享血缘祖先按完成节点缓存且仍拒绝超过 64 层。脚本预检的数字词法不会吞掉后续运算符或函数名；
  创建事务竞争失败会释放尚未归属 run 的脚本引用。Agent 对完整数据使用 `assert_all`，
  对 List 列使用失败关闭的严格锁步 `explode`；每条用户消息最多四次 `run_result_analysis` 调用（含预检失败），第五次返回
  `analysis_repair_budget_exhausted`，对话总轮次为 12。分析详情返回实际冻结 RSS、hash、engine snapshot 和按 ordinal 排列的
  三类输入，不重新读取 live 来源。

## Backend dependency baseline

2026-10-24 完成后端直接依赖刷新：`argon2 0.6.0`、`sha2 0.11.1`、`tokio 1.54.1` 和
`zip 9.1.0`；新增直接使用的 `getrandom 0.4.3`、`hex 0.4.3`，移除未直接使用的 `reqwest`、
`schemars` 与 `rand_core`。ZIP 继续关闭默认 feature，仅启用 `deflate`；Arrow 与 Parquet 保持
`60.0.0` 对齐。升级只包含必要的 API 兼容修改，不改变 REST/SSE、数据库、Agent 工具或引擎边界。

## Maintainability baseline

后端以 `cargo fmt` 和全 target、全 feature 的零警告 Clippy 作为提交门槛，前端以全量 Vitest 和生产构建作为提交门槛。
2026-11-04 的第一阶段全仓维护性整理已经完成，公共实现收敛以下重复逻辑：

- Parquet artifact 元数据由 `ArtifactMetadata::parquet()` 统一创建；
- staged artifact 到 `ArtifactDraft` 由 `ArtifactMetadata::into_draft()` 统一构造；
- `artifact.rs` 保留唯一 CAS commit/配额/link 创建内核，上传原文件提交不再复制该算法；
- `artifact_refs.rs` 统一用户 scope 解析与已有 link 的 retain/release，版本、资源、运行和工作流
  repository 不再直接更新 `ref_count`；
- 仿真、分析与比较事件中的数据集引用由 `ResultOutputRef::from_dataset()` 统一映射；
- 仿真和分析仓储共用内部 `StateTransition` 表达 running/failed 状态字段；
- `AppState` 和 `RunService` 使用具名依赖结构装配，删除按参数排列的构造函数链；
- API 公开错误响应由 `api/error.rs` 统一构造，同时保留各领域错误类型和稳定 code；
- 后端测试应用、临时引擎与 HTTP 请求夹具集中到 `backend/src/testing/` 和 `backend/tests/common/`；
- 前端请求错误解析、下载和取消信号由 `api/client.ts` 统一处理；
- 前端重复 DTO builder 集中到测试专用 `src/test/fixtures.ts`，每次构造的自有默认值相互隔离，传入 override 仍由调用方持有；
- 历史搜索的 SQL、结果映射和索引重建步骤集中定义，仓储异步边界保持可读。
- 第二阶段把 tensoreval 进程职责拆为 `execution`、共享 `result_scan`、`monitor`、`import` 和 RAII `task_file`；退出后只做
  一次独立 final scan，monitor 不再维护另一套扫描规则，取消 import/projector future 会清理临时 RSS/wrapper；
- 引擎资源职责拆为安全树 `tree`、snapshot `loader` 和不可变 `publisher`；发布器独占 inventory/hash/staging/rename/rebase，
  loader 不再消费虚假的 binary feature 集合，启动仍保持 capability probe → load → publish 的独立失败关闭顺序；
- 删除 `STATIC_MODEL_TABLES` V3 过渡常量和 `EngineExecution` 类型别名，模型 20 表与含 `para` 的 21 个 import 输出分别使用
  `MODEL_TABLE_OUTPUTS`、`STATIC_IMPORT_OUTPUTS`，运行结果结构直接命名为 `EngineRunOutput`。
- 上传确认由 `UploadConfirmationService` 单一编排，`UploadConfirmationRepo` 单一拥有 claim/执行锁、子发布、案例切换和
  batch 收尾；普通上传与案例整体切换只在 `PublicationStrategy` 选择一次，前者保持模型/资源双子事务，后者保持单事务切换。
- 上传生命周期与格式处理已拆分，`UploadProcessor` 独占 DSS/案例/归档/CSV/Excel/Parquet 处理；alias、opaque token 和候选状态
  分别由 `resource_alias.rs`、`opaque_token.rs`、`upload_candidate_policy.rs` 提供唯一应用层策略。
- 数据资源 facade 继续保持不变，但 structured replacement、deletion 和 Struct Parquet codec 已拆为内部子模块；repository 仍只有
  一个 `DataResourceRepo`，替换和删除事务分文件实现。版本发布/激活保持在 `VersionRepo` 主体，版本删除事务独立在
  `version_deletion.rs`，没有与上传模型候选应用或发布 receipt 合并。

领域错误类型仍保留在 adapter、repository 和各 application service 内，避免把不同边界的稳定错误码合并成
一个含糊的全局错误。旧的 application 构造变体、测试 `spawn_with_*` 分支、前端手写下载分支和重复本地 DTO builder
已经移除。上述两阶段整理不改变 REST/SSE、数据库 schema、Agent 工具或引擎合同。
本轮上传/模型版本/数据资源所有权整理同样不改变 HTTP 路由、JSON DTO、稳定错误码、数据库 schema 或前端交互；
`frontend-design.md` 和功能目录因此无需行为性修改。

2026-11-05 的研究配置、受管工作流与普通运行所有权整理已经完成：

- `StudyConfigurationService` 保持 facade，准备、输入编辑、确认快照与纯策略分别由
  `study_configuration_prepare.rs`、`study_configuration_inputs.rs`、`study_confirmation.rs` 和
  `study_configuration_policy.rs` 拥有；
- `WorkflowInputRepo` 是 retry/rerun 解析冻结 Struct 输入、显式 replacement 血缘和 legacy overrides 的唯一仓储边界，
  `StructOverlayService` 只 staging 私有 Parquet，artifact/link 与 workflow/run 输入在原事务内一并提交；
- `ManagedWorkflowRepo` facade 下的确认、retry、attempt/终态和恢复事务分别位于独立子模块，repository 只接收
  `ManagedWorkflowStartCommand`，不依赖 application DTO；
- `execution_input_tree.rs`、`execution_results.rs` 和 `execution_failure.rs` 只共享安全输入树、物理 Parquet 事实和有界脱敏诊断；
  `WorkflowWorker` 仍独占 author/repair、修正预算、managed strict contract 与终态发布；
- `RunService` facade 下的单次执行、open/frozen 结果策略与发布、删除编排分别由 `run_execution.rs`、
  `run_results.rs` 和 `run_deletion.rs` 拥有，普通运行没有 repair 路径；run 删除 token/影响/墓碑事务也已从主仓储文件拆出。

该整理不改变 REST/SSE、JSON DTO、稳定错误码、数据库 schema、Agent bundle/权限或前端流程。功能目录只把两条已合并的
行为测试引用更新为当前测试符号，没有新增或删除公共合同。

2026-11-05 的结果读取、分析、比较与图表维护阶段（8.6）已经完成；设计/计划提交为 `09a0b56`、`a2688c6`，
实施提交序列为 `3020383`、`10ac54b`、`992da49`、`8d59375`、`7d47ddb`、`8bfd27b`、`055e874`：

- `ResultSourceService` 成为 live dataset 用户作用域、会话、schema、artifact 与内容 hash 的唯一应用层来源事实，
  dataset page/download、分析输入和图表读取复用它；`ParquetDataFrameReader` 继续独占物理 Parquet 读取语义；
- 分析的单次输入解析/冻结/staging 与输出验证/提交/失败清理由 `analysis/inputs.rs`、`outputs.rs` 分离，
  比较的纯兼容性策略与受控 RSS 生成由 `comparisons/compatibility.rs`、`script.rs` 分离；两个公开 service facade、
  状态机、事务和错误码未改变；
- `ChartCompiler::compile` 保持入口不变，公共候选/预算/schema 与 line、bar、scatter、heatmap、boxplot、histogram
  六类算法分模块；图表 service 的来源解析、Plot Data 物化和冻结展示/cursor 也分离，已保存图表仍不依赖 live 来源；
- 前端 `ChartBuilder` 收敛为组合层，纯字段映射、六类 config seed/build、capability/preview/save Hook、模板控件和显示控件
  分离；浏览器仍只产生受控 `ChartConfig`，`chart-model-v1 → EChartsOption` 仍只在本地确定性 adapters 中完成。

机械审计和合同 diff 确认本阶段没有新增/修改公共路由、DTO、消息、稳定错误码、migration、图表合同、功能目录或
Agent bundle/权限；没有 adapter 外进程启动，也没有把任意 ECharts option 或物理路径带入公共边界。

2026-11-05 的 Agent、工具、Prompt 与知识资源维护阶段（8.7）已经完成；设计/计划提交为 `ef1dbd2`，实施提交为
`d7d706d`、`e0e34d9`：

- V4 manifest `allowedTools` 现在实际决定每次对话的工具暴露集合与顺序；Rust 私有 catalog 只映射静态实现构造器，
  启动和装配均双向拒绝缺实现、额外实现与重复实现；
- `AgentKnowledge` 在 hash、bundle/engine contract 和 skill requiredTools 之外，继续拒绝空白、空集合和重复工具名；
  Prompt skill index 与 contract manifest 都读取同一个已校验 knowledge 对象；
- 生产 main 预检得到的 knowledge 直接注入 `AppState`，不再在 application 层硬编码重载 bundle；源码删除未注册的
  `create_script` 实现、对应 service 依赖，以及直接拼接未校验 system/skill-index 的旧 Agent 构造入口；
- 公开工具仍为 23 个、skills 仍为 5 个，bundle 保持 `v4.4.0`；HTTP/SSE、数据库、稳定错误码、运行 provenance、
  ScriptAuthor/FailureAnalyzer 隔离和功能目录均未改变。

2026-11-05 的 API、前端状态与界面整合维护阶段（8.8）已经完成；设计/计划提交为 `4c5edc4`，实施提交为
`01058ec`、`fe7b373`：

- dataset、data resource 与 model DataFrame 下载端点通过 API 内部 attachment helper 统一文件读取和响应 header，
  各 handler 仍按用户作用域解析稳定资源 ID 并决定领域文件，路由、媒体类型、文件名和错误码未改变；
- 前端用小型 request-generation gate 统一一次性读取的取消、代次与卸载失效，修复 comparison 切换后的迟到覆盖并提供独立
  loading/error/retry；数据资源工作台、图表读取和 capability 读取同样拒绝旧响应；
- 资源和已保存图表的 cursor 结果只复用按稳定 ID 覆盖且保持首次顺序的纯合并函数，分页、轮询和 mutation 继续由领域 hook
  持有；显式资源刷新会使同会话旧请求与旧分页失效；
- 会话、运行、数据资源和模型版本删除共享可访问的 impact dialog 外壳，领域 preview/token/副作用保持分离；旧 token 被拒绝后
  重新预览并要求再次确认，模型版本删除不再使用 `window.confirm`；历史版本激活放弃草稿仍保留独立明确确认；
- 删除无消费者的 `useAnalysisRun` 和只转发 `useChartView` 的 `useDatasetView`。本阶段没有改变公共路由、DTO、消息、稳定错误码、
  migration、功能目录、Agent 权限、ChartModel/ECharts 或 Parquet 合同。

2026-11-05 的全局验证、部署与文档收敛阶段（8.9）已经完成；设计/计划提交为 `2ffa23d`，实施提交为 `b5779fe`：

- release semantic assertions 不再维护完整工具 allowlist；真实发布和手工全案例 journey 从当前 Agent manifest 读取并传入
  `allowedTools`，段落级工具子集、skill 门禁、稳定 ID 与副作用次数规则保持独立；
- `scripts/test-release-integration` 删除过期的 `v4.2.0` 报告断言，直接比较报告版本与当前 manifest；release config 测试也
  比较 `.env.example` 和 manifest，不再复制工具数量或 bundle 版本；
- 部署与集成测试文档把 144/144、profile 和代表运行数明确标为 2026-10-30 的历史候选证据；新候选必须从本次动态
  snapshot 重新产生零失败报告，不把旧数量当作接收门槛。

2026-11-10 的后端可维护性与源码文档阶段在不改变公共行为的前提下完成：

- 81 个 HTTP handler/health 入口补齐本地执行语义 Rustdoc；method/path 仍由 `api/mod.rs` 的生产 Router 与
  `route_manifest()` 同一注册表决定，三类 DataFrame 端点共用保持原顺序/重复项语义的 `api/query.rs` 列解析；
- durable 事件按 wire/card 投影、持久化写入和 session broadcast 拆为 `events/mod.rs`、`writer.rs`、`bus.rs`，
  write-before-publish、operation revision、SSE replay 和公开导出保持不变；
- 托管结果 schema/dtype/unit/非空校验集中到 `workflow_result_contract.rs`；repository 的连接本地
  `last_insert_rowid` 集中到共享 helper，调用仍紧跟同连接 insert；
- E2E 事件提交故障新增 app scope + session 作用域计数，控制路由的全局一次性注入保持兼容，不同临时数据库的同号
  session 在默认并行测试中不再互相抢占；
- adapter/Agent/engine resource、组合根、应用门面、认证/catalog/ingestion/storage、repository 与工具注册补齐所有权 Rustdoc。
  `catalog/schema.rs`、事件投影、图表公共合同和 `workflow_worker.rs` 仍保留各自完整合同/编排，不为缩短文件复制规则。

机械合同审计确认本阶段没有改变前端 DTO、migration、功能目录、81 条路由、消息/工具 manifest 或 Agent bundle 权限；
所有进程启动仍只存在于 `backend/src/adapters/`。

## Hard boundaries

所有 tensoreval 调用必须经过 adapter；所有 repository 查询带 `UserId`；所有模型和结果正文使用 Snappy Parquet；浏览器与
LLM 不接触物理路径。脚本创建不运行，模型修改、案例应用和研究请求不隐式发布；只有用户本轮明确要求发布时，Agent 才能以
刚检查到的精确草稿 ID/revision 生成并自动激活版本。单条聊天消息不可删除，只能通过影响预览和短期
token 删除整个会话。删除确认后先隐藏会话并取消其 Agent/engine 工作，再清理内容并保留最小 tombstone。终态运行通过影响预览和
短期 token 删除，运行及其全部直接结果原子 tombstone；历史版本删除和单结果删除使用各自明确规则。

运行创建、列表和详情统一返回不可变脚本名。前端运行记录默认收起，按冻结审计信息显示研究类型；成功记录展开后按需列出全部
存活数据集，失败记录显示实际阶段、服务端清洗后的公共原因、退出码、起止时间和耗时；tensoreval 非零退出时还显示有界多行报错，
其中服务器绝对路径和控制字符在持久化与出网两层清理。删除单个数据集会失效同会话运行结果缓存，
不会删除运行或自动启动新运行。

启动会功能性探测当前 `TENSOREVAL_BIN` 的命名 Parquet 和两种模型导入能力；启动后替换 binary
无需重启，下一次调用直接使用路径上的当前普通文件，只有文件不存在或不再是普通文件时才拒绝。资源扫描限制为 512 篇
Markdown、单篇 4 MiB、文档合计 64 MiB、2,048 个案例、每案例 10,000 文件/2 GiB、依赖深度 64；变更资源树
后也必须重启。案例只发现 `SPARROWZZ_DIR/dss/rssbundle` 下直接含 manifest 的 `.rssbundle` 目录；运行时允许没有案例。
manifest 只有逐字段匹配启用的 snapshot projection profile 才可导入。候选发布门禁要求
不可导入案例为零，并对当前全部 bundle 逐一真实运行 projector。2026-11-15 本次 snapshot 为 193/193 可导入、
171 成功投影、22 失败；失败包括 LineCode 端子不匹配、EPRI source 异常、8500/GFM 对象不支持、无负荷拓扑、
Storage monitor、展平 asset 路径和二进制 SNG UTF-8 等当前引擎/资源回归，因而严格发布门禁保持失败。
8 个被引用 profile 的代表运行为 8/8，但不能代替全案例 193/193 要求。

## Reset and operation

`init_users.csv` 是编译输入，密码初始等于 ID。CSV 字节变化或从 v4.5.0 之前的开发 schema 切换后启动会返回或要求
空库重建；必须同时重置 SQLite 与 `DATA_DIR`，不能复用其中任一侧。公网可访问配置见
`docs/v4-deployment.md`，当前用户密码策略是已接受的试用风险。

## Verification

后端全量测试覆盖 schema、adapter、导入、版本、模型表读取、脚本、运行、删除、派生、比较、认证、恢复和配额。前端
Vitest 覆盖公共类型、state、workspace、模型表、脚本卡、运行与数据工作台。Playwright 覆盖真实浏览器到
Vite/Axum/SQLite/CAS 的身份、导入、分层案例目录与窄屏详情、显式运行、可展开运行详情与多结果选择、派生血缘、删除、恢复、恶意 ZIP、配额和无障碍。
最终命令与真实 LLM provider/tensoreval 候选门禁见部署文档。

研究配置合同由 `backend/tests/study_configurations.rs` 覆盖：显式 Newton、目录动态模型输入、保护模型范围、独立
`para`、多资源不猜选、Struct 私有用户/selector 覆盖、source-less 默认值、revision/用户隔离、无提前 confirm 路由及受控列映射发布。

当前代码确定性基线（不含下述真实相邻 eig-rs 资源树断言）通过 `cargo fmt --all -- --check`、
`cargo clippy --all-targets --all-features -- -D warnings`、后端全量测试（145 条 library 用例及全部 integration target）、
57 个文件/304 条 Vitest、生产构建、32 条 Playwright 旅程，以及 PR lane 360/360 功能证据、307/307 公共合同和
release lane 337/337 功能证据、100% 功能追溯；候选门禁另以真实
所选真实 LLM provider、当前 eig-rs/tensoreval、动态门面与案例快照完成规划、执行、分析、比较和删除全旅程。
候选门禁中的 tensoreval 固定以 `--no-default-features --features tensoreval-cli,with_dsa_mumps` 构建，不使用
eig-rs 默认 features。

2026-11-03 的运行私有 Struct 参数变更已通过后端聚焦测试（study configuration、managed workflow、retry/rerun、run lifecycle）
和前端 `StudyConfigurationCard` 20/20 聚焦用例。因同一工作区存在并行修改，本轮全量 Rust/Vitest/build/Playwright/coverage
验证按用户要求暂缓，以上“当前确定性基线”不作为这批未完成全量验证的新增证据。

2026-11-04 的用户配置图表工作台已通过 `cargo fmt`、全 feature 零警告 Clippy、49 文件/258 条 Vitest、生产构建、
31 条 Playwright 旅程和 350/350 PR 功能覆盖。后端全量测试中的代码与临时 e2e-server 测试通过；真实相邻 eig-rs
资源树门禁当前单独报告 7 个 `case_projection_invalid` 案例（四个 DistanceRelays、GFL IEEE123、InductionMachine 和
59NRelayDemo），因此在外部资源合同修复并重跑前，不能把本次变更声明为候选发布全绿，也不能通过修改 zjudss 放宽该门禁。

2026-11-04 的维护性第一阶段在当前代码上重新通过 50 文件/265 条 Vitest、生产构建、31/31 Playwright、后端格式与
全 feature 零警告 Clippy；跳过且仅跳过上述一个真实资源树验收断言后，后端其余完整 `e2e-test` 套件通过。精确的
`cargo test --features e2e-test` 仍只在
`current_eig_rs_tree_is_accepted_without_commit_hash_or_exact_example_count` 报告以下 7 个外部
`case_projection_invalid`，所以候选发布状态没有被误标为全绿：

2026-11-04 的维护性第二阶段完成 adapter process 与 engine resource tree/loader/publisher 边界拆分后，再次通过后端格式、
全 target/all feature 零警告 Clippy、跳过且仅跳过同一外部资源断言的完整 `e2e-test`、50 文件/265 条 Vitest、生产构建、
31/31 Playwright，以及 350/350 功能证据、297/297 公共合同和 100% PR 追溯。未跳过的后端命令仍只报告下列同一 7 个
相邻资源树 `case_projection_invalid`，没有新增代码失败，也未放宽资源合同。

- `Examples/DistanceRelays/DistanceRelayTest.rssbundle`
- `Examples/DistanceRelays/ReverseDistanceRelayTest.rssbundle`
- `Examples/DistanceRelays/ReverseTD21RelayTest.rssbundle`
- `Examples/DistanceRelays/TD21RelayTest.rssbundle`
- `Examples/IBRDynamics_Cases/GFL_IEEE123/Run_IEEE123Bus_GFLDaily.rssbundle`
- `Examples/InductionMachine/Run.rssbundle`
- `Examples/Scripts/59NRelayDemo.rssbundle`

2026-11-04 的 Artifact/数据库仓储维护阶段已将 CAS commit 收敛为单一内核，并将已有
scope link 的 retain/release、重复逻辑引用聚合、checked arithmetic 和可信用户 scope 解析集中到
`artifact_refs.rs`。上传原文件幂等重放、模型 clone、数据资源转移、普通运行和受管工作流的事务/
tombstone 边界保持不变。本阶段通过后端格式与全 feature 零警告 Clippy、50/50 个文件共
265/265 条 Vitest、生产构建、31/31 Playwright、350/350 功能证据、297/297 公共合同与 100% PR
追溯。精确后端全测仍只报告上述同一个真实 eig-rs 断言和同一 7 个案例；仅跳过该断言后，
其余完整 `e2e-test` 套件通过，因此候选发布状态仍未被标记为全绿。

独立的 `./scripts/test-manual-case-journeys` 可由测试人员显式选择运行当前 snapshot 的全部可导入案例，或以
`CASE_JOURNEY_EXAMPLE_ID`、`CASE_JOURNEY_FACADE`、`CASE_JOURNEY_RESUME_REPORT` 聚焦/续跑。它逐案例验证导入确认、
自然语言发布、手册原文提示词、研究确认、脚本/修正、运行和结果，并增量写入 `target/manual-case-journeys/report.json`；
该长测不属于 PR、日常回归或候选发布门禁。已接受快照的 150/150 只证明 projector 发布门禁，只有一次显式完整长测的报告全部通过，
才能声明 150 个案例的自然语言全链路通过。

案例库确认已切换为当前会话案例整体替换：单事务发布/激活模型版本与配套资源，普通上传仍保持双子事务；确认卡展示影响并保护准备后的并发变更。旧协议的部分发布案例批次需重新准备，不自动补齐为案例切换。验证以本次 case_import、data_resources、workspace_versions 和浏览器案例旅程为准。

2026-11-04 的上传、模型版本与数据资源所有权维护阶段已通过后端格式、全 target/all feature 零警告 Clippy，以及
`upload_batches`、`case_import`、`model_imports`、`data_resources`、`study_configurations`、`managed_workflows`、
`version_deletion`、`model_versions` 和 `workspace_versions` 定向行为测试。新增回归锁定重新解析失败后的 artifact 清理、
不受支持解析设置不破坏旧候选、structured replacement 源不可读时不提交新 artifact、版本 busy/无效或过期 token，
以及版本删除与 artifact 引用释放的事务原子性。最终全仓验证已执行：前端 50 个文件 265 项测试与生产构建通过，
功能覆盖 350/350、公共契约 297/297；后端跳过已知外部资源断言后的 `e2e-test` 全套通过。未跳过运行仍只受上文
同一真实 eig-rs 资源树断言及 7 个外部 `case_projection_invalid` 阻塞，本阶段未放宽该合同，也不将候选发布标记为全绿。

2026-11-05 的研究/workflow/run 所有权整理以 `67e2d34..317bf6b` 八个独立提交完成。机械审计确认旧
`study_struct_overlays`/`materialize_*` 路径、repository 对 `PreparedStudyConfirmation` 的依赖、retry 私有随机/hash 实现、
retry/rerun 对底层 lineage helper 的直接调用，以及 adapter 外的进程启动均不存在。后端格式和全 target/all feature
零警告 Clippy 通过；精确跳过唯一外部资源断言后完整 `e2e-test` 通过；前端 50/50 文件、265/265 Vitest、生产构建、
31/31 Playwright、350/350 功能证据、297/297 公共合同和 100% PR 追溯通过。未过滤后端测试仍只报告上文同一断言和
同一 7 个 `case_projection_invalid`，因此候选发布状态仍未标记为全绿。

2026-11-05 的 8.6 阶段在提交 `055e874` 后完成最终验证：后端 `cargo fmt --all -- --check` 与全 target/all feature
零警告 Clippy 通过；未过滤 `cargo test --features e2e-test` 只在
`current_eig_rs_tree_is_accepted_without_commit_hash_or_exact_example_count` 报告上文完全相同的 7 个
`case_projection_invalid`，其余 engine resource 测试为 32/32；跳过且仅跳过该精确外部断言后，完整 `e2e-test`
套件通过。前端 52/52 文件、275/275 Vitest 和生产构建通过；PR 功能覆盖为 350/350、公共合同 297/297、30/30
目录条目，追溯率 100%。本机没有配置候选发布要求的 `TENSOREVAL_BIN`、`SPARROWZZ_DIR`、真实 LLM secret、
`INIT_USERS_CSV` 或 `target/eig-rs`，因此没有把未运行的真实 binary 构建和 LLM 发布全旅程记为通过；相邻资源树七案例
状态仍是外部兼容性阻塞，候选发布仍未标记为全绿。

2026-11-05 的 8.7 阶段通过后端格式、全 target/all feature 零警告 Clippy，以及 Agent knowledge、factory、tool
manifest、contract manifest 聚焦测试。完整 `cargo test --features e2e-test` 仍只在同一
`current_eig_rs_tree_is_accepted_without_commit_hash_or_exact_example_count` 外部资源断言报告相同 7 个
`case_projection_invalid`；精确跳过且仅跳过该断言后，其余完整 Rust 套件通过。8.7 没有修改前端或公共合同，前端与
功能覆盖将在 8.8/8.9 全局门禁统一复验。

2026-11-05 的 8.8 阶段通过 attachment 三类端点的后端聚焦测试、54/54 文件共 284/284 项前端 Vitest 和生产构建。
全量 Vitest 首次在受限环境中仅因开发服务器无法监听 `127.0.0.1` 失败；允许回环监听后原命令全绿。Playwright、功能覆盖、
后端全量格式/Clippy/test 与发布配置将在 8.9 全局门禁统一复验。

2026-11-05 的 8.9 最终门禁通过后端格式和全 target/all feature 零警告 Clippy。受限环境首次让 `e2e_server` 的回环监听
返回 `Operation not permitted`；允许本机回环后，未过滤完整 Rust 套件只在
`current_eig_rs_tree_is_accepted_without_commit_hash_or_exact_example_count` 精确报告上文同样 7 个外部
`case_projection_invalid`，`engine_resources` 其余 32/32 通过；跳过且仅跳过该断言后其余完整 `e2e-test` 通过。
前端 54/54 文件、285/285 Vitest、生产构建和 31/31 Playwright 通过；PR 功能门禁为 350/350 功能证据、
297/297 公共合同、30/30 目录条目和 100% 追溯。本机未配置 `TENSOREVAL_BIN`、`SPARROWZZ_DIR`、真实 LLM secret、
`INIT_USERS_CSV` 或 `target/eig-rs`，因此真实候选发布 lane 未执行；当时候选发布仍受相邻资源树七案例阻塞，未标记为全绿。

2026-11-06 eig-rs `4f191f05c` 与 sparrowzz `86c5b92` 完成 Dynamic V13 Monitor 合同后，zjudss 将
`resultSelector.valueSource` 切换为 `profile.resultMap(manifest.projection.results)`，并把受管结果校验为原生
`study.results` 的非空、唯一、有序子集，同时继续精确校验 profile 映射、target 和 binding。新增行为测试证明
16 个原生结果/15 个受管结果可导入，而未知、重复、重排和错误映射仍失败关闭；release wrapper 也会在 Cargo 启动前
删除旧报告，失败候选不再复用历史证据。

本轮通过后端格式、全 target/all feature 零警告 Clippy，以及允许本机回环后的未过滤完整
`cargo test --features e2e-test`；`engine_resources` 为 35/35，`process_engine_v4` 普通套件为 18/18。
真实 `scripts/test-release-engine` 使用 binary SHA-256
`c7dce676f954d090780a6f9ff7b4f81382e4d16e047d8292169c74cb0742a369` 和 snapshot
`ers_7d30a9cba13a8bf2ba4741e4fa2010df`，通过 19/19 ProcessEngine、150/150 案例 projector、0 失败，
并通过 6/6 被引用 profile 的代表运行。先前 7 个 `case_projection_invalid` 外部阻塞已经关闭；这不等同于尚未运行的
150 案例自然语言全链路长测，也不替代下一次 binary/snapshot 的新报告。

2026-11-10 本阶段实际通过以下确定性门禁：

- `cargo check --release`，项目自身不再报告 test-only `EngineResourceSnapshot::minimal` dead-code warning；
- `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo doc --no-deps --all-features`；
- 允许本机回环监听后，以默认并行度运行未过滤的 `cargo test --features e2e-test`，全部通过；其中
  `engine_resources` 35/35、`process_engine_v4` 18/18，合同 manifest 与并行故障注入测试均通过；
- `./scripts/check-functional-coverage --require-pr`：30/30 目录条目、350/350 功能证据、297/297 公共合同、
  100% PR 追溯，`gatePassed=true`。

本阶段未修改前端，因此没有把未执行的 Vitest/build/Playwright 记为新增证据；也未重新运行真实 LLM provider、
`scripts/test-release-engine` 或 150 案例自然语言长测，不能用上述确定性门禁替代下一候选的真实发布 lane。

2026-11-10 无固定引擎超时与用户取消阶段通过后端格式、全 target/all feature 零警告 Clippy、允许本机回环后的未过滤
`cargo test --features e2e-test`、54/54 文件共 292/292 项 Vitest、生产构建和 32/32 Playwright。PR 功能门禁为
351/351 功能证据、298/298 公共合同、30/30 目录条目和 100% 追溯。生产 `tensoreval` 不再使用墙钟截止时间；测试看门狗
仍保持有界，其中进程心跳看门狗按全套并行负载放宽到 10 秒。恢复与受管研究浏览器旅程也已改用当前 cancellation/候选变化合同。

2026-11-13 当前结果自然语言分析阶段已通过后端格式、全 target/all feature 零警告 Clippy、当前结果/Prompt/Agent bundle/
工具合同聚焦测试，以及精确跳过当前外部 eig-rs 资源树断言后的完整 `e2e-test`。未过滤 Rust 套件的唯一失败是该外部树
19 个 facade catalog entry 中只有 18 个启用；应用未放宽资源合同。前端 55/55 文件共 295/295 项 Vitest 与生产构建通过；
本阶段引入 `analysis_intent_invalid` 后，PR 功能门禁定义增加为 352 项功能证据和 299 个公共合同。Playwright 为 31/32；唯一失败可稳定
复现于既有数据资源原文件下载把中文 display name 直接写入传统 `filename` 响应头，当前 Chromium 以非法 header 字符拒绝，
与本阶段结果上下文和分析链路无关，本阶段没有越权改变该公共下载合同。随后为稳定复现该单项而执行的聚焦 Playwright
重跑覆盖了全量 `e2e-routes.ndjson`；因此当前工作树重新执行覆盖门禁得到 331/352（94.034%），但 299/299 公共合同仍全部
注册。这是运行证据文件的当前状态，不把此前全量浏览器运行产生的完整结果冒充为聚焦重跑后的现状。

2026-12-01 审查修复：Agent bundle 更新为 `v4.5.1`，移除 Agent 最终确认工具，由用户 REST/UI 冻结；启动工具增加当前消息授权，所有联仿资源工具限制当前会话。工作台补齐旧研究选择及服务端偏移分页。确定性浏览器联仿测试改用真实 HTTP/SQLite/CAS，只替换外部 CosimEngine；原先全拦截 HTTP 的成功记录不能作为实际路由证据。完整 Z8 的真实 LLM、普通比较/图表接入仍 pending，不因这些修复宣称交付。最终验证结果以本轮命令报告为准。

## 2026-12-10 DOC 1_1上游增量与消费端边界

上游eig-rs／Sparrowzz已新增原样 `Examples/DOCTechNote/1_1.dss`，当前209/63/576。
Normal与Newton均通过两阶段各1170节点、源／损耗、68完整保护绑定／终态、77计量定义、
1315支路与624负荷归属、231边界相V/I/PQ和81几何矩阵分量；固定门限1e-3、精确线路模型。
发布冻结Newton／exact，改名搬移Parquet逐字节一致；参考资产现为493个case、839张受管理CSV。
只提升1_1，其余三个DOC入口未提升。原始Snapshot未采样，不声明积分／容量／EEN／UE或67寄存器映射；
新区域策略拒绝Take、Save、自动采样及负荷调整。详见[引擎证据](../../eig-rs/sparrowzz/dss/rssbundle/doc_1_1_publication_evidence.md)。
本次只补文档，未覆盖本文件已有未提交进展。既有208/208真实ProcessEngine投影和8类profile代表运行
仍是此前snapshot的验证记录；新增案例的服务重启、snapshot和ProcessEngine／LLM旅程尚未执行。


## 2026-12-10 代码注释与当前文档核对

- 对照生产代码修正README、架构、API、数据库、模型工作区、Agent、前端与部署说明，明确V4产品合同与V5 Agent包
  版本的区别。当前工具／skill数量和bundle默认值以manifest及RuntimeConfig为准；历史日期记录保留原验收口径。
- 明确普通上传双子事务、案例单事务发布并激活、受管研究最终确认创建provisional run的区别；案例有效性、模型范围
  及诊断分类均来自snapshot合同，不能固定为20表或把所有含diagnostic的名称排除。
- 10个源码文件只调整注释，说明schema缓存/alias回退、默认值编码、执行副本生命周期、确认事务和前端请求代次。
  `.env.example`只修正注释，删除固定120秒超时的过时说明；所有配置项取值保持原样。
- 纠正initial与增量迁移、启动先资源预检后数据库恢复的说明；LLM凭据在请求Agent构造时检查，健康探针不验证LLM。
  联仿配置确认与启动分离，专用rows/download仍用于面板预览下载，统一工作台另使用datasetId。
- 静态审查记录的现有限制（本轮未修改运行行为）：执行副本强制 `para.line_model=exact`、按合同完整重写输入列集并
  丢弃额外列，缺省非空标量可补零；具体空值/constructor边界见[执行输入准备](architecture.md#execution-input-preparation)。
  顶层defaults不随 `explicit_default` 序列化，不进入单个schema hash，原始catalog仍参与snapshot身份。
- 前端另有待行为复现的风险：联仿 `selectStudy/show` 与上传mutation返回缺少统一的请求代次保护；
  `StudyConfigurationCard` 的 `run` 在await后读取调用前闭包error，失败时可能给出成功通知。
  这些发现仅来自本轮源码审查，未宣称已修复；此前序列研究配置及后端质量门禁限制继续保留。
- 验证：10个源码文件剔除整行注释/空白后与HEAD完全一致，环境模板非注释行一致；本轮相关Markdown相对文件链接有效，
  `git diff --check`通过。Agent知识8项、公共合同2项、前端4个聚焦文件57项通过，前端生产构建通过。
  `cargo doc --locked --offline --no-deps`成功生成Rust文档；未重跑完整Rust/Vitest/Playwright或真实依赖发布门禁。
  前次680通过/4失败及已单项复验的结果仍按上一节记录，不将本轮注释核对记为全仓测试通过。

## 2026-12-10 DOC 1_2增量与后续停止条件

上游原样新增DOC 1_2，当前210/62/576；参考清单494个case／848张受管理CSV。
无需生产代码改动，Normal／Newton均以exact和固定1e-3门限通过两阶段各1170节点、源／损耗、
68保护器绑定／终态、77计量定义、1315支路／624负荷归属和231边界相V/I/PQ。
发布冻结Newton／exact，改名搬移实际Parquet一致，最终节点最大归一化复电压误差4.42e-6。
详见[1_2证据](../../eig-rs/sparrowzz/dss/rssbundle/doc_1_2_publication_evidence.md)。
继续2_1时，原始Open缺省端子被拒绝；诊断副本补原生端子2后在保护后计量失败，原生9个计量边界断开。
需扩展活动端子和开断计量区域合同，达到用户停止条件，2_1／2_2未提升。
本轮仅同步文档，既有208/208 ProcessEngine及8类profile代表运行记录不扩写为210/210；新增案例未做服务验收。


## 2026-12-10 明确代码缺陷修复与最终回归

本节关闭前述代码审查中的已复现缺陷，历史日期记录保留当时状态。

- 执行输入树逐字节复制冻结RSS与普通Parquet，删除强制 `line_model=exact`、完整列重写、额外列丢弃与缺失值补零。AOE策略仍按独立合同验证解包。
- Struct替换与私有overlay保留完整有效值的字段省略和显式nullable null，不重新插入目录默认值；缺少必填字段失败。差异按真实列名比较，元数据与实际编码列/行数一致。零列只能按允许零行的合同编码，不能伪造单行。
- schema有效defaults进入内部hash并传递到继承、side schema和门面身份，公共DTO与无defaults的历史hash保持兼容；alias回退跳过未成功解析的候选。
- 有序多阶段研究按实际 `sequence_plan` 展开结果；冻结私有Data型 `sequence_request`，retry/rerun复用或沿显式replacement血缘重建。`<index>.<publicName>` 选择器映射到真实RSS可执行的 `stage_<index>_<publicName>` 绑定。元数据读取与展开结果均有行数、解压字节、JSON和选项数预算。
- 前端配置mutation只在本次成功时通知；会话/配置/研究切换、关闭预览与卸载淘汰旧响应。联仿慢轮询不会相互取消或复活已删除运行；上传批次独立保护，失败保留编辑与幂等ID，确认响应丢失后恢复轮询，稳定批次key保持连续确认流程。
- 各组缺陷均有修复前失败、修复后通过的回归；独立复核发现的空对象元数据、上传编辑恢复与序列读取容量问题已一并关闭。当前API/架构/前端/测试设计及功能目录已同步，无新增公共路由、DTO或错误码。

最终确定性验证：`cargo test --locked --offline --features e2e-test --no-fail-fast` 共66个结果目标、722通过、0失败、2 ignored（真实引擎专用用例）；前端61文件/367测试、生产构建与34/34 Playwright通过。Rust格式与全target/all-feature零警告Clippy通过；PR追溯32/32条目、436/436功能证据、381/381公共合同，100%。

使用显式匹配binary和当前只读Sparrowzz另跑真实引擎：210/210案例可导入且投影成功、0失败，20/20门面启用，8种被引用profile代表运行通过；两个有序阶段真实测试均执行通过（IEEE519六个精确结果与未注册Harmonic→Snapshot转换拒绝）。
报告为 `target/release-integration/engine-report.json`，snapshot `ers_05aeda0a8e642c9623dc83001db2a926`，binary SHA-256 `479e92dec3fcf690bd7d8e5500e33533dbb31b14f39c09844b35dd74af3d2cbb`。原208案例报告保留为 `engine-report-before-confirmed-fixes.json`。

完整 `scripts/test-release-engine` 首轮因AOE旧断言失败：真实引擎只输出最终时点的普通电压，策略仍完整执行四步；当前引擎 `qsts_output.rs` 和 `result_projection.rs` 已明确该末态语义，上游AOE示例文档仍写旧形状。测试已按精确末态与完整策略时间线对齐；故障场景只验证故障前咨询及取消audit，四步运行由solve trace证明。不再声称验证前三时点或故障前电压历史。12月3日HELICS大小写compose外部阻塞未在本轮重测或关闭。未重启生产服务、替换正式包或执行真实LLM全案例长测。

最终 `scripts/test-release-engine` 全部5个测试目标/43项通过、0失败、0 ignored，包含AOE七种变体、210案例投影、8类profile代表运行、真实比较和有序阶段精确结果。`aoe-strategy-report.json` 七条case全部成功，binary身份与engine报告一致；最后的格式、全target/all-feature严格Clippy及PR追溯复验仍通过。该门禁不包含HELICS独立发行与真实LLM长测，不能替代正式部署验收。

## 2026-12-10 DOC 2_1上游边界闭合

此前暂缓的DOC 2_1已在上游原样接入，当前211/61/576；参考清单499个case／862张受管理CSV。
没有新增电气模型或更换powerio版本：现有执行拦截接口下放已确认的Line活动端子，保留原始源和事件；
共享native_snapshot区域支持开断边界；无故障、本地DOC的被动矩阵Snapshot在开断后继续求解；
公开端口电压从原母线读取。两算法以exact和固定1e-3门限核对两阶段2340节点、源／损耗、
68保护器和9个实际开断目标/端子、77计量定义、1314支路/624负荷、231边界相V/I/PQ。
原位及改名搬移Parquet一致，最终1170节点误差1.35e-5。见[2_1证据](../../eig-rs/sparrowzz/dss/rssbundle/doc_2_1_publication_evidence.md)。
未采样Snapshot的Take／Save等限制保留；2_2未提升。本轮仅同步文档，没有重启或部署，
原有208/208消费端投影和8类profile代表运行记录不扩写为211/211。

## 2026-12-10 DOC 2_2上游接入

上游原始DOC四例现均已接入，资源累计212/60/576，参考清单500个case／873张受管理CSV。
本轮仅三处生产文件局部补齐：DSS故障引用按大小写不敏感绑定实际母线ID；复用已有开断后重算，
仅为被动矩阵Event Snapshot的单个永久同母线相间故障、本地全端子单次DOC／确定时限过流保护开放有界组合。
没有新电气模型、依赖更换或门面/schema字段变化。Normal／Newton显式exact、固定1e-3，核对两阶段2340节点、
源／损耗、76保护器、35个实际动作及0／0.1秒时刻、77计量定义、1315支路／624负荷与231边界相V/I/PQ。
最终故障仍启用但隔离，电流为零；实际Parquet最大归一化电压误差1.47e-6，改名搬移一致。
见[2_2证据](../../eig-rs/sparrowzz/dss/rssbundle/doc_2_2_publication_evidence.md)。本轮仅同步文档，未部署或重启，
原有208/208消费端投影及8类profile代表运行记录不扩写为212/212。

## 2026-12-10 Transmission候选最新复核

DOC四例接入后，上游按顺序复核Transmission的Master／Run_IEEE30，两项仍未接入，资源数量保持212/60/576。
原样CLI首阻断为事件／源文件顺序，历史Model 3旧诊断已更正；仅规范路径后拒绝activeactor。
固定原生后端在Set ActiveActor=1报Actor不存在，首次3530节点Snapshot在官方100次迭代设置下未收敛。
需要独立Actor／A-Diakoptics编排及可用完整原生参考，已达小改接入的停止边界；不以截取首Solve替代完整官方研究。
见[上游复核证据](../../eig-rs/sparrowzz/dss/rssbundle/transmission_recheck_evidence.md)。本轮仅同步停止依据，
未改引擎或服务资源、未部署／重启，既有208/208消费端验收记录不扩写。


## 2026-12-10 上游剩余60项全量扫描

上游冻结最新DOC门禁引擎，对60项原样入口完成120次转换／严格Newton探针，无超时；6项仅linked成功且均缺Circuit bootstrap，严格检查0通过。
发布资源仍212／60／576，没有新bundle或消费端能力声明。按下一步工作分为6项优先验证、29项编排／器件／动态专项、
20项会话／辅助／模板、2项缺外部资产、3项原生参考／求解合同阻断；不能将所有剩余项一律视为大改。
建议先验证RunVplot缺失主文件别名与SeasonTarget季节映射，再评估Celso模型调用／BatchEdit及Storage InvControl扩展。
补充原生只检查执行完成及最后状态，未宣称完整轨迹数值通过；VCCS／WindGen等仍有实际模型缺口。
详见[逐项报告与机器证据](../../eig-rs/sparrowzz/dss/rssbundle/remaining60_scan_20261210.md)。
本轮仅同步文档，没有修改服务资源或引擎、部署或重启，既有消费端投影和代表运行验收范围不扩写。


## 2026-12-10 RunVplot与基础SeasonTarget上游接入

上游按60项扫描建议顺序新增两项，当前214个bundle、58个未发布入口及576个片段，正式参考502个case／882张受管理CSV。
RunVplot原归档缺Master.dss，本例显式补同目录官方Master_ckt5.dss的同字节别名；原入口与其他资产保持字节，不提供通用缺文件回退。
基础SeasonTarget保留SeasonRating／SeasonSignal及XYCurve，仅无StorageController／EnergyMeter的单步Snapshot准入，季节过载CSV不生成。
两例Normal／Newton exact通过原生门禁，实际Parquet原位／改名搬移一致；全目录运行时投影214启用／0禁用、完整性零诊断，相关Rust664项及目录Python98项通过。
见[RunVplot证据](../../eig-rs/sparrowzz/dss/rssbundle/runvplot_ckt5_publication_evidence.md)与[基础SeasonTarget及年度停止](../../eig-rs/sparrowzz/dss/rssbundle/season_base_publication_evidence.md)。
年度临时候选虽然约12秒完成，完整轨迹失败：原生储能即时动作可重采样取消Reg2升档，PSA普通路径先完成调压后采样储能。
需共同控制队列专项改造；年度默认步数、季节目标数组和内部曲线下放候选已撤回，年度不发布，后续候选未继续。
本轮仅同步上游事实，未改服务资源、部署或重启，既有消费端投影及代表运行验收范围不扩写为214/214。

## 2026-12-10 Celso上游候选停止记录

上游继续复核Celso IEEE123模型，发布仍214个bundle／58未发布入口／576片段，正式参考仍502个case／882张CSV。
补官方同字节线路定义别名并明确调用方Snapshot后，临时导入候选能够执行、281节点与独立搬移通过，
但完整526线路相端口近零PQ未通过固定1e-3：Normal最大约2.93mVA，Newton约1.57mVA。
原生同次Solve的61s端口KCL也有约1.42mVA残差，已超过当前近零量测1mVA绝对门限；
需独立处理低阻抗支路数值稳定性与参考精度，不删除失败端口或放宽门限。三处小修候选已撤回，Celso未发布。
详见[上游复核与独立复现](../../eig-rs/sparrowzz/dss/rssbundle/celso_recheck_evidence.md)。本轮只同步文档，
未修改引擎或服务资源、部署或重启，消费端历史验收范围不扩写。


## 2026-12-11 214案例消费端同步验收

- 只读核对当前Sparrowzz的214个已发布rssbundle、58个未发布入口和576个片段。相较12月10日消费端210案例snapshot，新增DOC 2_1、DOC 2_2、RunVplot与基础SeasonTarget。四例均沿用 `dss_execution`／`ds_execution_plan`，没有新门面、profile、上传格式或公共DTO。案例从启动snapshot动态发现，无需固定修改数量或复制上游bundle。
- 显式使用当前引擎与资源树，真实 `release_engine_cases` 2/2测试通过：214/214案例可导入且投影成功，0不可导入、0投影失败；20/20门面启用，8种被引用profile代表运行成功。逐例核验有序Snappy Parquet输出及Model/Data/Struct/diagnostic合同。
- 报告为 `target/release-integration/engine-report.json`，snapshot `ers_55c4eb9b8dbee616c9dce1649cd9c7e1`，binary SHA-256 `9f48bcda562523c486fafd33d3bea25e98d659d2a538098bc60ac3d1f91d5dba`；实际binary为 `../eig-rs/target/psa-full-regression-cache-20261204/release/tensoreval`。先前210案例和AOE报告保留为 `engine-report-before-214.json`、`aoe-strategy-report-before-214.json`。
- 资源加载45项、投影兼容8项、手册提示词与续跑报告8项通过；PR功能追溯32/32条目、436/436功能证据、381/381公共合同、100%。新增四例均复用既有统一执行计划提示词；没有把代表运行当成四例逐一受管工作流或真实LLM验收。
- 当前完整 `scripts/test-release-engine` 在AOE门禁失败，诊断 `strategy_manifest_invalid`。已核对上游本地策略manifest和 `aoe_custom_strategy.md`：当前字段为有序 `control_models`，旧 `models` 明确拒绝；本项目 `ingestion/aoe_bundle.rs` 校验及canonical生成仍用 `models`。这是独立策略包合同变化，214案例投影通过不关闭该缺口；本轮不修改AOE上传格式或放宽失败断言。
- RunVplot只在其bundle内显式补官方同字节主文件别名；基础SeasonTarget只准入无StorageController／EnergyMeter的单步Snapshot。年度共同控制队列、Celso精度和Transmission Actor等既有未发布范围保持当前上游边界。
- 本轮仅更新当前验收文档与报告，保留已有未提交DOC文档增量；未改生产代码、引擎资源工作树、配置或不可变历史资产，未部署或重启生产服务，也未执行收费LLM全案例长测、完整Rust/Vitest/Playwright或独立HELICS发行门禁。运行中的服务需要配置匹配binary并重启后才会加载214案例的新snapshot。


## 2026-12-11 AOE control_models格式修复

- 关闭上节同步验收发现的AOE manifest不兼容。上传校验及canonical内容身份使用非空有序 `control_models`，拒绝旧 `models` 及混用；不接受未知字段，也不放宽路径、哈希、模型顺序、数量、点表或同步策略规则。
- Agent创建包也写入 `control_models`，模型文件生成到 `aoes/`；受控模型读取按该声明白名单执行。工具参数、资源摘要和持久化内部模型列表仍使用 `models`，保持原公共DTO与权限集合。旧包需重新发布新资源，不修改既有artifact/hash或冻结输入；manifest、points及下载继续按存储字节读取，旧格式模型读取和执行失败关闭。
- Agent bundle升为 `v5.2.1`、AOE skill为 `1.2.1`，依次更新skill正文→index→manifest哈希链；启动默认值、环境模板、合同和e2e构造均同步。显式设置旧 `AGENT_BUNDLE_VERSION` 的部署需更新配置，不自动修改本机 `.env`。
- 红绿回归覆盖新格式上传、有序多模型/可选case、旧/混用字段拒绝、生成ZIP实际manifest、`aoes/`模型读取与canonical下载。修复前6项失败已捕获，修复后AOE资源9项、包合同8项均通过；AOE/知识/启动/合同/工具聚焦共6目标53项通过。独立复核未发现Critical/Important，完整hash链已核对。
- 当前真实 `scripts/test-release-engine` 全5目标43项通过、0失败、0 ignored，AOE七条变体全部成功；214/214案例投影、8类profile代表运行、比较和多阶段精确结果通过。实际binary与snapshot身份仍为上节记录，报告已更新。
- 未重启或部署生产服务，未执行真实LLM全案例长测或独立HELICS发行门禁；此前HELICS大小写compose阻塞不在本轮声明关闭。已有用户DOC文档增量保留。

- 最终完整 `cargo test --locked --offline --features e2e-test --no-fail-fast`：66个结果目标，723通过、0失败、2 ignored（真实引擎专用用例已在上述release门禁实际执行通过）。Rust格式、全target/all-feature零警告Clippy、PR功能追溯32/32条目、436/436功能证据、381/381公共合同及Markdown相对链接检查均通过。前端代码未改，本轮不重复此前Vitest/Playwright或生产构建。
