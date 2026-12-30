# V4 开发状态

> 当前实现：负荷预测等辅助 DataFrame 使用独立数据资源库，不进入模型版本；V4 基线从空数据库建立，
> 不迁移或兼容 V3 持久化数据。已确认需求、架构决策与踩坑见
> [`ARCHITECTURE_DECISIONS.md`](ARCHITECTURE_DECISIONS.md)（原设计规格与详细实施计划已归档，可从 git 历史恢复）。
> V4 的空库合同、模型与数据资源、目录驱动研究、受管工作流、历史恢复和前端工作台已落地。
> 当前运行合同为V4，Agent bundle为V5 `v5.2.2`，两者版本含义不同。下方带日期记录保留当时的验收口径；
> 当前能力以源码、manifest 和当前设计文档为准。

## V4 implementation progress

| Task | Status | Evidence |
|---|---|---|
| Task 1：空库 schema、配置与合同基线 | complete | `6607387`，V4 schema/config/manifest 聚焦测试 |
| Task 2：动态 DataFrame 研究门面 | complete | 独立 catalog 版本、动态门面真实目录门禁、隔离诊断、传递 schema/hash、current snapshot 事务 |
| Task 3：统一 tensoreval 进程边界 | complete | 双流有界捕获/完整 hash、运行中结果监控、无固定执行超时、future drop 时终止进程组、最终严格扫描、无部分结果 |
| Task 4：统一上传、解析设置与用途确认 | complete | upload batch API、24h 可配置 TTL、并发 reservation、CSV/Excel/Parquet/DSS/案例候选、20+para 拆分、动态 catalog 表头推断 |
| Task 5：独立数据资源发布与管理 | complete | model/resource 双子事务、普通 Data/Struct 资源、替换/删除/提升、资源分析、4 个 Agent 工具 |
| Task 6：目录驱动研究配置 | complete | revision 状态机、动态 model/Data/Struct/结果卡、唯一资源自动绑定与真实多资源消歧、server-owned 结果 selector、受控列映射、待确认结果可继续编辑、最终确认准备合同、3 个 Agent 工具 |
| Task 7：durable 消息、历史锚定与会话删除 | complete | 3 种 revisioned 操作卡、`messageId:revision` SSE、连续 around window、影响 token 删除与统一取消 |
| Task 8：V4 Agent bundle 与受控工具 | complete | `v5.2.2`、6 个按需 skills（含 `study-planning@1.8.0`、`aoe-strategy@1.2.1`）、36 个对话工具；对话 Agent 可按需读取 active 模型、当前结果和本地 DataFrame 后直接生成受控 RSS，最多四次分析调用、12 轮对话；无聊天普通脚本创建、图表创建、自动确认或旧规划权限 |
| Task 9：受管工作流状态机 | complete | 原子确认、用户参数与结果 selector 私有 overlay、可空 source/effective 冻结输入且不发布 Struct 资源、provisional run、专用 ScriptAuthor、candidate/父 attempt、查询/取消 API、启动恢复 |
| Task 10：脚本生成、执行与自动修正 | complete | RSS 必需语法章节优先注入 generation/repair、结构合同强制多结果方括号解构、冻结输入树、共享调度与会话取消、tensoreval 立即执行、3 次修正/4 次执行上限、原样修复只审计不重跑、64 KiB 脱敏 stdout/stderr、带日志引用的结构化失败分析、精确结果合同、独占原子结果发布与崩溃孤儿回收 |
| Task 11：脚本重跑、失败重试与运行删除 | complete | 最新所需输入冻结、用户/selector overlay 按显式 replacement 血缘跨 retry/rerun 重建、source-less 与旧 snapshot 兼容、开放/精确结果合同、派生 retry workflow、输入差异确认、普通 run 持久失败日志/智能分析、run/result 原子 tombstone、artifact 引用释放 |
| Task 12：统一上传与数据文件工作台 | complete | 旧模型导入前端已移除、durable batch 摘要恢复、用途/隐藏 sheet/双子事务确认；案例完整卡归入模型工作区，普通上传完整卡归入数据文件页；资源分页预览/下载/删除/replacement、模型版本描述 |
| Task 13：研究确认与受管执行前端 | complete | 对话内上传摘要与可按配置记忆收起状态的研究配置卡、只呈现待处理输入、参数模板只读与运行覆盖提示、server-owned selector 隐藏、错误自动展开、目录类型参数、revision stale 刷新、attempt/取消/失败重试、精确脚本定位、run 删除影响确认 |
| Task 14：确定性全链路测试与功能追溯 | complete | 34 条 Playwright 旅程；当前门禁数量以 `check-functional-coverage` 本次输出为准 |
| Task 15：文档、真实依赖门禁与发布切换 | implemented / release pending | 261案例真实投影、10类profile运行及完整真实引擎43项通过；HELICS 26项真实门禁（含大小写模型）通过；真实LLM、正式包及部署独立验收 |
| 用户配置图表工作台 | complete | 六类受控配置、capability/预览/保存/会话发现/删除七条 API、不可变 Snappy Parquet Plot Data、来源删除后恢复、390px 与跨用户浏览器旅程；不授予 LLM 图表权限 |
| HELICS 联合仿真 | complete / verified | `PSA_HELICS_BIN` 可选；独立 `CosimEngine` 完成 project/validate/compose/run、Parquet 清单/哈希与进程组取消；多网络配置、运行/结果 API、前端工作台与 8 个 Agent 工具已接入。V5 起成功结果同时发布为普通 `result_datasets`（带 `datasetId` 与 `result_dataset_sources`），可进入统一结果工作台；比较支持运行对与显式 dataset-pair（含 cosim 同名结果）。真实 one-MG 配置→组合→运行→结果回归（含大写母线 ID）通过；Agent 可发现最新研究与运行；终态运行删除支持影响预览、token 校验、artifact/工作目录清理和会话删除统计 |

旧模型导入前端协议和旧确认界面已经移除，不提供兼容层。Playwright 已统一使用 V4 upload batch、
数据资源和受管研究全链路旅程。

## Current release

V4 已直接替换未上线的旧版本。当前产品合同是模型版本、独立 Data/Struct 资源、目录驱动研究配置、确认后受管
生成/执行/修正，以及可再次运行和删除的脚本结果；数据库只支持空库初始化，不存在旧协议兼容层。

| Area | Status | Evidence |
|---|---|---|
| 固定用户与隔离 | complete | Argon2id、HttpOnly Cookie、跨用户 404、SSE 撤销 |
| 统一上传 | complete | DSS/ZIP/CSV/Excel/Parquet/案例的可恢复候选、解析设置/用途确认、model/resource 双发布、部分成功重试与确认幂等 |
| 独立数据资源 | complete | 会话唯一 alias、原文件/规范 Parquet、Struct 覆盖预览、重新上传替换、删除影响、结果提升和分析输入 |
| 草稿与版本 | complete | expected revision、整表覆盖、显式发布/激活、影响预览删除 |
| 案例库 | complete | 当前snapshot的261案例资源合同及真实ProcessEngine投影通过，10种profile代表运行通过；有序阶段结果选择已修复，真实LLM长测独立验收 |
| 脚本与运行 | complete | 受管 Agent 脚本已实现候选持久化、直接执行、自动修正和冻结结果合同；所有生产 tensoreval 调用默认运行到完成，普通运行与工作流可由用户取消并终止进程组；两者共用脱敏日志/失败分析器，失败进度卡可恢复展示诊断；成功脚本单次运行读取最新所需输入，失败脚本可比较输入后派生“重新尝试”，手写/上传脚本开放结果合同且不修正；终态 run 支持影响预览和原子删除 |
| 结果与派生 | complete | 单结果删除、active 模型/结果/本地数据混合分析、完整 RSS 与冻结输入详情、用户配置图表、比较和 tombstone 血缘；跨 active 版本结果失败关闭，图表冻结来源快照与自己的 Plot Data |
| 前端 | complete | 三列/窄屏、模型详细说明先于研究配置卡、配置卡按浏览器会话记忆收起状态且错误自动展开、Struct 参数显示只读模板身份与本次运行覆盖、运行摘要与失败原因/耗时/全结果选择、排队/运行中取消入口及中性“已取消”终态、普通运行与研究工作流共用失败诊断面板、成功研究的脚本/运行结果成果归组与脚本锚定、pending-only 轮询、结果数据表、用户配置图表工作台、active/draft/历史模型表只读工作台、登录用户菜单 |
| Agent bundle | complete | V5 `v5.2.2`、6 个按需 skill（含 `study-planning@1.8.0`、`aoe-strategy@1.2.1`）、36 个受控工具；DeepSeek/百炼 provider；结果分析可读取有界实际数据并直接生成 RSS，普通仿真脚本仍由隔离 ScriptAuthor/固定入口管理；发布、研究结果修改与最终确认权限保持原边界 |
| 发布门禁 | not fully verified | 普通引擎 43 项及 HELICS 26 项已通过；真实 LLM、正式包和部署待验收 |

## 当前验证基线

2026-12-30 上游同步验收使用 eig-rs `37e9a7292` 和 SparrowZz `8574c5f`。同日维护整理后重新执行普通引擎、HELICS 和后端验证，前端验证沿用上游同步验收结果。产品能力以运行时实际 snapshot 为准，历史验收记录保留在 git 历史及 [架构决策](ARCHITECTURE_DECISIONS.md)。

| 验证项 | 本次结果 |
|---|---|
| `scripts/test-release-engine` | 5 个目标、43 项通过。261/261 案例真实投影成功（不可导入 0），10 类 profile 代表运行成功，20/20 门面启用，11 个启用投影 profile，AOE 7 个变体通过 |
| `scripts/test-helics-release` | 4 个目标、26 项通过。两个应用案例完成 project/validate/run/replay；普通及大写母线模型完成确认、组合、运行和结果发布 |
| 后端 `cargo test --features e2e-test` | 整理后全量 726 项通过（含 196 项单元测试）；2 项真实序列测试在默认回归中标记忽略，已由普通引擎发布门禁执行并通过 |
| 前端 `npm test -- --run` / `npm run build` | 367 项通过，生产构建成功 |
| `npm run test:e2e` | 34 条 Playwright 旅程通过 |
| `cargo fmt` / `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `scripts/check-functional-coverage --require-pr` | 436/436，100% |
| 真实 LLM、正式包与部署 | 待独立验收 |

用于真实引擎验收的身份如下。

- `tensoreval` SHA-256 `af4642d2f0945efe66d4fc90bcfb88456d6ff96d9f8b1e501f445373b4b92d3c`，资源 snapshot `ers_2c5a3aa34115f434430a339a5539d705`。
- `tensoreval-helics` SHA-256 `a39955f362bf82761f3bd25db32cb69723651f93b37ec775f25b7755675ee159`。

2026-12-11 曾验证 214/214 案例及 8 类 profile 代表运行。DOC 1_1/1_2/2_1/2_2、RunVplot 与基础 SeasonTarget 复用 `dss_execution`／40 表／`ds_execution_plan`，AOE 策略包迁移至 `control_models`。当前算法、输入及结果合同见 [引擎算法与产品配置对照](engine-solver-configuration.md)。

当前支持范围和停止条件以资源树的 [发布清单](../../eig-rs/sparrowzz/dss/rssbundle/docs/README.md) 为准，WindGen 与 NCIM 暂缓。Transmission、Celso、SeasonTarget 年度研究以及 DOC、RunVplot 等历史证据见 [12 月发布与复核记录](../../eig-rs/sparrowzz/dss/rssbundle/docs/history/publication-2026-12.md) 与 [机器证据索引](../../eig-rs/sparrowzz/dss/rssbundle/docs/evidence-files.md)。诊断副本不登记为已发布案例。

## 2026-12-30 上游合同同步

本次同步的机器目录版本为 DataFrame schema v4、functions v2、study facade v2（20 个门面）和 case projection v2。实际门面、schema、案例和投影 profile 继续由启动加载动态确定。

- 执行计划参数使用目录新增的 `result_steps`（`final` / `all`）；V14 暂态动态岛结果单独使用 `result_frames.network_dynamic_v14_island_status`，含 `gfm_owners`，而前奏及普通执行的岛表仍保留原合同。交接证据必须来自同一次 Snapshot，按源修订验证。多阶段最新源码已经注册 HarmonicT→Snapshot/Daily 续接，真实负例改为独立单次 Harmonic→Snapshot，继续验证原稳定拒绝诊断。Agent `v5.2.2` / `study-planning@1.8.0` 已同步这些语义。详细字段与原生能力边界见 [引擎配置对照](engine-solver-configuration.md)。
- 基础 RSS 与 DSS 资源移动到 `dss/basic`；AOE 发布和真实 LLM 夹具生成使用新路径。原生 TSA/AOE 工作流与 HIL 工具的直接能力由各工具文档声明，受管门面仍以机器目录为准。
- HELICS 可执行文件现为 `tensoreval-helics`。`dss/helics/catalog.json` 继续定义应用发布模板；另行登记在 `examples.json` 的原生示例和开发附件不参与模板快照，源目录其他未登记项仍被拒绝，已发布案例内部严格验证文件闭包。生产 QSTS 运行报告使用 `run-report.json`、`report/evidence.json` 和重放接受时步，单体潮流对照由上游开发测试独立维护。
- 维护整理将 HELICS 根目录及路径校验集中于 `helics_tree`，加载器与发布器共用目录合同；进程监控使用 `MonitoredDirectory` 和 `ScanPhase` 显式表达目录类型与运行阶段；Agent bundle 默认版本集中声明，并由测试校验与 manifest 一致。多阶段研究的正向投影与运行测试、单次 Harmonic 续接拒绝测试各自独立，覆盖相应引擎合同。模块职责见 [系统架构](architecture.md#backend-code-organization)。

## Runtime contracts

- 后端 Cargo package 与 library crate 均为 `zjudss`；`backend/` 只是仓库目录名，Rust 调用点使用
  `zjudss::`。
- Agent bundle：`v5.2.2`，目录 `backend/resources/agent/v5`；研究规划 skill 为 `study-planning@1.8.0`，结果分析 skill 为 `result-analysis@1.3.0`，比较 skill 为 `comparison@1.2.0`，AOE 策略 skill 为 `aoe-strategy@1.2.1`。
- LLM provider：缺省为 DeepSeek；也可通过 `LLM_PROVIDER=bailian`、显式模型、同地域 API Key 和 OpenAI-compatible endpoint 使用百炼。两者共用同一 Agent、工具和 ScriptAuthor 合同。
- HELICS engine contract：`psa-helics-parquet-v1`。配置 `PSA_HELICS_BIN` 时启动预检
  `capabilities --json` 与 `cosim contract --json`，对已发布 QSTS 案例执行 project + 全部命名 Parquet validate + 实际 run，再加载
  `SPARROWZZ_DIR/dss/docs` 的 HELICS 文档/catalog 与 `SPARROWZZ_DIR/dss/helics/catalog.json` 所声明的应用案例并发布独立不可变快照；未配置时 HELICS 不可用，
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

- 公共实现保持单一归属：`AppState::assemble` 使用具名依赖；`api/error.rs` 统一公共错误响应而各领域错误类型保持独立；`api/query.rs` 统一列解析；durable 事件拆为 wire/card 投影、持久化写入与 session broadcast；`workflow_result_contract.rs` 统一托管结果合同。详细模块职责见 [系统架构](architecture.md#backend-code-organization)。
- CAS/引用：`artifact.rs` 的 `commit_draft_in_transaction` 独占 commit/配额/去重/link 创建；`artifact_refs.rs` 独占用户 scope 解析与已有 link retain/release；各领域 repository 只决定引用集合、事务、stale/404 与 tombstone。
- 引擎与资源：adapter process 拆为 `control`、`execution`、`result_scan`、`monitor`、`task_file`；engine_resources 拆为 `tree`、`loader`、`publisher`，保持 capability probe → load → publish 的独立失败关闭顺序。
- 上传/工作流/运行：`UploadConfirmationService`/`UploadConfirmationRepo` 独占确认 claim/执行锁/幂等/双子事务或案例切换；`StudyConfigurationService`、`WorkflowInputRepo`、`ManagedWorkflowRepo` 与 `RunService` 保留稳定 facade，按确认/retry/attempt/终态/恢复/删除/发布拆分内部模块和 immediate transaction，repository 不接受 application DTO。
- 结果/分析/比较/图表：`ResultSourceService` 统一 live dataset 来源事实，`ParquetDataFrameReader` 独占 Parquet 读取，分析 inputs/outputs、比较兼容性/脚本、六类图表算法与物化服务按不变量分离；前端通过 `api/client.ts` 统一请求/下载/取消，新请求 generation gate 与 impact dialog 复用公共外壳而不合并领域状态机。
- 维护性整理只做行为保持的职责收敛，不按文件长度拆稳定枚举/schema/测试，不引入全局 service/错误/状态框架、OpenAPI 或 `missing_docs`；不改变 REST/SSE、DTO、稳定错误码、数据库 schema、Agent bundle/权限或引擎合同。完整归属表见 [系统架构](architecture.md#backend-code-organization) 与 [ARCHITECTURE_DECISIONS.md](ARCHITECTURE_DECISIONS.md) ADR-17。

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
manifest 只有逐字段匹配启用的 snapshot projection profile 才可导入。候选发布门禁要求不可导入案例为零，并对当前全部 bundle 逐一真实运行 projector、对每个被引用 profile 至少运行一个代表；当前验证基线为 261/261 投影成功与 10 类 profile 代表运行，历史失败报告不得替代本次新 snapshot 的证据。

## Reset and operation

`init_users.csv` 是编译输入，密码初始等于 ID。CSV 字节变化或从 v4.5.0 之前的开发 schema 切换后启动会返回或要求
空库重建；必须同时重置 SQLite 与 `DATA_DIR`，不能复用其中任一侧。公网可访问配置见
`docs/v4-deployment.md`，当前用户密码策略是已接受的试用风险。

## Verification

后端测试覆盖 schema、adapter、导入、版本、模型表、脚本、运行、删除、派生、比较、认证、恢复与配额；前端 Vitest 覆盖公共类型、state、workspace、模型表、脚本卡、运行与数据工作台；Playwright 覆盖真实浏览器到 Vite/Axum/SQLite/CAS 的身份、导入、案例目录与窄屏详情、显式运行、运行详情/多结果、派生血缘、删除、恢复、恶意 ZIP、配额和无障碍。命令、功能目录和测试分层见 [自动化集成测试设计](integration-testing-design.md)；真实 LLM/引擎候选门禁、HELICS 与部署流程见 [V4 部署与发布](v4-deployment.md)。

- `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --features e2e-test`；
- Vitest、生产构建、Playwright 与 `./scripts/check-functional-coverage --require-pr`；
- 发布候选以真实 `tensoreval` 与所选 LLM provider 运行 `scripts/test-release-engine` / `test-release-integration` / `check-functional-coverage --require-release`；真实 LLM 全案例长测另行显式 opt-in。

测试数量、通过项和 snapshot/binary 身份以当次实际命令报告为准；历史日期验证记录已归档到 git 历史与 `ARCHITECTURE_DECISIONS.md`，未执行或外部阻塞的 lane 不记为通过。
