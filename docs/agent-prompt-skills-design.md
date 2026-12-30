# Agent Prompt、Skills 与工具

## Bundle

生产 bundle 位于 `backend/resources/agent/v5/`，版本 `v5.2.2`；`backend/resources/agent/v4/` 保留为历史 bundle。manifest 固定 system prompt、skill index、
engine contract、允许工具和文件 SHA-256；启动时完整验证。修改包内文件时应按skill正文→skill-index→manifest
顺序重算哈希：skill-index保存各正文的SHA-256，manifest保存system与skill-index的SHA-256，计算对象均为文件实际字节，
包含换行。只修改注释或文案也不能跳过校验。可用 `agent_knowledge` 测试验证嵌入包，禁止通过关闭hash校验恢复启动。
Rust 运行入口统一使用 `agent::knowledge::DEFAULT_AGENT_BUNDLE_VERSION` 作为默认请求版本。
升级 bundle 时同步修改该常量、manifest、skill-index 和 `.env.example`；配置显式版本仍须通过 manifest 版本及摘要校验。
`agent_knowledge` 测试验证默认版本与内嵌 manifest 一致，合同导出和 E2E 环境共享该常量。

Agent prompt 只常驻策略，不常驻整套引擎文档。

## Skills

按需 skill 为 `model-intake@1.1.0`、`study-planning@1.8.0`、`aoe-strategy@1.2.1`、`result-analysis@1.3.0`、
`comparison@1.2.0` 和 `troubleshooting@1.0.0`。AOE 策略的创建、读取和 QSTS 绑定工具受 `aoe-strategy` skill gate 约束。
读取和绑定还校验当前会话，同用户其他会话的 ID 统一返回 `not_found`；绑定/解绑后持久化并发送最新 revision 的研究配置卡。
结果分析和比较要求先加载对应 skill；实际引用保存在资源/运行/
分析快照中。

`aoe-strategy@1.2.1` 使用当前统一包 schema/schema_version及有序 `control_models`，拒绝旧 `models` manifest；
工具入参和资源摘要的 `models` 保持模型列表语义，服务端生成文件使用 `aoes/`。case 可选、非 command delay 必须留空，
TIME/STATIC/EVENT、策略故障与轨迹组合、audit/source 区别均按当前文档执行。应用只绑定稳定资源 ID 的本地 ZIP；
引擎多来源/远程/显式根及 Rust-only stream/continuation 能力不授予对话 Agent 额外权限。

`study-planning@1.8.0` 根据当前有效目录解释 `result_steps` 的末步/全时步选择、V14 的同一 Snapshot 前奏交接、动态孤岛所有者结果及 Harmonic/HarmonicT 的阶段续接差异。对话 Agent 只从受管门面查询结果准备研究。未登记的原生 AOE 工作流、TSA、HIL 直接入口通过按需文档解释能力边界；HELICS 继续使用独立工具与已发布应用模板。

`result-analysis` 明确要求每条 RSS 声明以分号结束，右侧必须是返回 DataFrame 的函数调用；完整复制也要根据实际
schema 使用 `select(col(...), source)`，不能生成 `derived = source` 这类 alias 直赋值。用户在同一条消息中要求先读
schema 再执行分析时，Agent 必须在读取后继续调用 `run_result_analysis`，不能只汇报 schema 后结束本轮。工具的
`intent` 是去除首尾空白后 1 到 1000 个 Unicode 字符的审计说明字符串，不参与脚本执行；空白或越限返回
`analysis_intent_invalid`，不会创建分析记录。skill 提供完整 JSON/RSS 参数示例并禁止 Python import。

对话 Agent 是结果分析 RSS 的直接作者。它只按需调用 `read_result_dataset`（最多 100 行/32 列，完整成功 JSON 最多 64 KiB；
超限时缩小行列投影）、
`read_model_dataframe(scope=active)` 或 `read_data_resource` 理解实际列、List 分量、单位和稳定键；非基本函数或签名不确定时
再查询并读取精确引擎文档。依赖完整数据条件时先用 `assert_all`，展开一个或多个 List/Array 列时用严格非空、等长、锁步的
`explode`，不能靠过滤、默认值或截断掩盖异常。active 模型与 dataset 混用必须来自同一精确模型版本；若检查后 active
版本切换，工具返回 `active_model_changed`，不得用同名表或新版本代替。

每轮对话还注入服务端生成的 `currentResultContext`。服务只在当前用户、当前会话最近 20 条运行中选择最新的
`succeeded` 且仍有存活 dataset 的运行；摘要只含稳定 dataset ID、名称、行数、大小、schema hash 与持久化列元数据，
不读取 Parquet 行或暴露物理路径。完整 JSON 最多 64 KiB，每个 dataset 最多 32 个列摘要，每个文本字段最多 256 个
Unicode 字符，并用 dataset、列和字段级标志明确裁剪。

自然语言结果处理只在名称与列元数据唯一匹配时默认绑定一个 dataset，并继续显式提交 `datasetId + alias`；同一运行的
其他结果不会被隐式复制或扫描。候选歧义时要求用户选择；裁剪影响判断时调用 `list_result_datasets`，上下文为 `null` 时
先查询运行历史再查询结果，不能据此断言尚未运行。显式多输入分析仍按原合同支持最多 20 个输入。纯画图请求进入结果
工作台；筛选、排序、聚合、统计、透视、关联、越限和派生进入分析，缺少阈值、单位或 List 分量时只询问必要信息。
Agent 不得声称图表支持合同中不存在的阈值线或点标记。

## Tool authority

当前运行时允许工具共 36 个（含 HELICS 模板/研究/运行/结果 8 个与 AOE 策略 4 个）：

```text
inspect_workspace       read_model_dataframe     search_study_facades
prepare_study           update_study_results     search_examples
inspect_example
modify_model            publish_model_version    list_result_datasets
read_result_dataset
run_result_analysis     compare_simulations
list_simulation_history search_chat_history      read_chat_context
get_storage_usage       load_agent_skill         search_engine_docs
read_engine_doc_section
list_data_resources     read_data_resource       update_data_resource_alias
promote_result_dataset
list_cosim_templates    list_cosim_studies       list_cosim_runs
prepare_cosim_study     update_cosim_study       run_cosim_study
get_cosim_run           read_cosim_dataset
list_strategy_bundles   read_strategy_bundle     create_strategy_bundle
bind_study_strategy
```

每个用户请求共享一个分析调用计数器：首次执行和可修正重试合计最多四次，预检失败也消耗预算，第五次稳定返回
`analysis_repair_budget_exhausted`。聊天循环 `MAX_TURNS=12`，只为容纳 skill、来源/文档读取和最多四次完整修正；轮次上限不能
绕过分析预算。`analysis_model_origin_mismatch`、`dataset_read_failed` 等非可修正来源/读取错误立即停止自动重试。

`backend/resources/agent/v5/manifest.json` 的 `allowedTools` 是工具暴露集合与注册顺序的唯一权威来源。服务先校验
bundle version、system/skill hash、skill requiredTools、工具名非空且唯一，再把 manifest 与 Rust 私有实现 catalog
双向核对；缺实现、额外实现或重复实现都会阻止启动。每次对话按已校验 manifest 顺序装配工具，Rust catalog 只保存
静态类型构造器，不再定义第二份权限清单。Prompt 中的 skill index 和 `/api/contracts` 工具清单也读取同一个已校验
`AgentKnowledge`。

V4 源码不再保留已撤权的 `create_script` 工具实现，也没有直接拼接原始 system/skill-index 的旧 Agent 构造入口。
对话 Agent 始终经 `AgentKnowledge -> PromptAssembler -> AgentFactory` 装配；通用脚本上传、固定 UI、隔离的
ScriptAuthor 和 FailureAnalyzer 边界不变。

Agent 可以检查工作区、查询普通数据资源、按用户明确要求修改 alias、把用户明确选定的结果提升为普通资源、修改
draft、读取运行/结果并创建派生分析或比较。图表不是模型权限：对话 Agent 没有创建、修改、复制或删除图表的工具，
也不生成 ECharts JSON；图表只由用户在结果工作台选择受控配置并通过固定 API 预览、保存。规划或分析普通 Data/Struct 输入前必须先列出资源，再按稳定
`resourceId` 读取，不能从历史名称猜测。提升候选不唯一时必须让用户选择 `datasetId`。只有用户当前消息明确要求发布或
生成当前模型版本时，Agent 才能在加载 `model-intake` 并调用 `inspect_workspace` 后，以精确 `expectedDraft` 调用
`publish_model_version`；成功会沿用版本服务的去重、描述规则并自动激活。导入完成、模型修改、准备研究以及“生成脚本/结果”
均不构成发布授权，草稿并发变化时必须重新检查，不能猜测新 revision。Agent 仍不能确认导入、应用案例、激活历史版本、
删除版本/结果、创建普通脚本或直接启动普通仿真运行；HELICS的 `run_cosim_study` 是受当前消息仿真授权约束的独立入口，
仍不能替代用户最终确认。`prepare_study` 要求模型根据当前用户目标和目录结果生成非空、最多 4000 个 Unicode 字符的
`explanation`，说明选择的方法与原因、输入/参数、计划结果和最终确认动作；服务端只补充实际标题与配置 ID。成功即表示本轮配置准备完成；后续 provider
收尾失败不会用通用错误覆盖已持久化的配置卡。

`update_study_results` 是唯一新增的研究配置写工具。它必须在当前消息加载 `study-planning` 后，以当前 durable 卡的精确
十进制字符串 ID、revision 和门面内结果 ID 调用；只允许当前会话的未确认配置。它不具备门面、输入、Struct 参数或最终确认权限，
也不会生成脚本、workflow 或 run。`configuration_stale` 后必须刷新卡片，不得猜测新 revision 或切换到另一张配置。
构建 Agent 历史时，服务先按当前用户和会话查询 `study_configurations` 的权威状态，只额外注入数据库中最新一张仍可编辑配置的
有界摘要：配置 ID、revision、状态、门面 ID、已选结果和可选结果 ID；持久消息中的旧 payload 不能单独把已确认、已失效或已取消
配置恢复为当前配置，也不会注入完整卡片或服务器路径。这样模型可以准确提交并发保护参数，同时保持上下文最小化。

该发布授权同时由工具运行时强制执行：授权只来自当前 request message，且本轮 `inspect_workspace` 记录的 draft ref
必须与 `expectedDraft` 完全一致。缺少明确发布意图或本轮检查分别返回 `publish_authorization_required`、
`workspace_inspection_required`；描述超限返回 `version_description_invalid`，不会发布草稿。运行时只接受消息开头的肯定发布命令；
否定、问句、引用或“如何发布”等解释请求不构成授权，宁可要求用户用明确命令重述，也不能误发布。

研究请求遵循 `load study-planning -> inspect_workspace -> search_study_facades -> prepare_study`。只有用户原文包含完整
`ds_...` 标识时才传 `explicitFunction`；Newton/牛顿法等算法名称保留在自然语言 `query`，目录搜索按核心字段与差异
相关度返回最匹配门面，不会根据网络拓扑改写用户选择。候选不唯一时 Agent 展示 `differences`，禁用门面显示合同诊断。
`prepare_study` 还会验证当前请求已成功调用 `inspect_workspace`；未检查 active 模型时稳定返回
`workspace_inspection_required`，不创建配置。通过后它使用目录 facade ID、结构化原始意图和上述详细 `explanation` 创建持久化配置卡，由服务端按门面动态展开实际 model/Data/Struct/结果输入。多个兼容资源不能猜选，
同门面历史 Struct 只形成复用建议。用户明确指定当前配置的结果时，链路为
`load study-planning -> update_study_results(exact configurationId/revision/results)`，成功后仍等待固定 UI 的“确认并生成脚本”。
配置卡未最终确认前，Agent 不得生成或运行受管脚本；运行时不存在绕过配置卡的旧规划或聊天脚本创建权限。

模型修改遵循 `inspect_workspace -> read_model_dataframe -> modify_model`。`read_model_dataframe(scope=active)` 在加载
`result-analysis` 或 `model-intake` 后可用，JSON 参数省略 `expectedDraft`；`scope=draft` 仅允许 `model-intake`，并必须携带
准确 expected draft。查询只允许表名、最多
32 个输出列、最多 8 个标量等值条件和 `1..=100` 行。服务端完整扫描得到准确 `matchCount`，序列化结果上限为
64 KiB。Agent 必须确认目标唯一并使用读取到的旧值，不能猜测 row key 或把截断结果当作唯一匹配。

## Stable arguments

工具只接收 session 上下文内的稳定资源 ID、expected draft、受控 patch/spec 和文本。禁止路径、URL、SQL、
shell 命令和任意图表 option。用户配置图表不进入 Agent prompt 或工具链。`modify_model` 使用 `tableName + rowKey + changes + expectedDraft`；
`read_model_dataframe` 使用 `scope + tableName + columns + equals + limit + expectedDraft?`，其中 active 省略该字段，draft 由服务强制要求；
`publish_model_version` 使用 `expectedDraft + description?`，服务端从当前消息 ID 生成幂等键，不接受 session/version/path；
`search_study_facades` 只接收查询词和可选显式函数名；`prepare_study` 只接收目录 facade ID、结构化原始意图、必填 `explanation` 和可选来源 workflow ID；空白或超过 4000 个 Unicode 字符的说明返回 `invalid_study_explanation`，且不产生领域写入；
`update_study_results` 只接收十进制字符串 `configurationId`、正整数 `expectedRevision` 和有序唯一 `results`；比较使用两个 run ID。模型范围不存在、查询无效、输出过大、草稿 revision
冲突和表不存在分别使用稳定错误码，工具响应不包含 artifact 路径。

配置确认后的脚本由独立无工具 ScriptAuthor 处理，不把脚本生成能力重新开放给对话 Agent。generation 和 repair 请求都包含冻结合同、
冻结输入快照，以及从本次启动发布的不可变 snapshot 中有界选取的引擎文档；RSS 顶层程序约束和多结果声明优先于按函数检索的章节。
repair 还固定包含当前脚本全文、脱敏且最多 64 KiB 的 stderr 与结构/结果诊断，并明确要求“只输出修改后的完整脚本，不要解释”。
ScriptAuthor 合同明确单结果使用 `name = function(...)`，多结果必须使用 `[name1, name2] = function(...)`，禁止无方括号或圆括号左值。
原始 stderr、服务器路径和 secret 不进入 LLM。

## Engine knowledge

服务启动时从当前 `SPARROWZZ_DIR` 动态发现、验证并发布不可变 snapshot，索引受控文档章节、catalog 和案例。
snapshot 由本次实际读取的字节计算，不比较 eig-rs/sparrowzz commit，也不要求固定案例数量；更新资源后需重启。
资源 loader 不接收也不推断 tensoreval binary feature 集合；binary capability probe 与资源 snapshot 校验是独立门禁，
启动仍先完成 probe，再 load/publish snapshot，任一失败都不开放服务。
Agent 先 `search_engine_docs`，再凭 section ID 读取需要的片段。文档检索把与查询词完全相同的函数章节标题排在包含泛化
词汇的索引页之前，保证 `join` 等精确签名先被发现；案例 search/inspect 只读，应用由固定 UI 完成。

V4 动态目录基础已经实现：`functions.json=2`、`study_facades.json=2`、`dataframes.json=4` 和
`dtype_grammar=1` 分别校验，不要求版本号相等。`study_facades.json` 是研究门面的唯一入口；输入种类、参数位置、
结果和选择约束均由该文件及传递 DataFrame schema 决定，`functions.json` 不再补齐研究门面。单个门面或传递 schema
无效时只禁用受影响门面并保留稳定诊断；文件缺失时发布“没有可用研究门面”的全局诊断。Agent 常驻摘要使用
`catalogSchemaVersions` 和门面启用/禁用数量，不注入完整目录。

`StudyPlanningService::search/get` 与 `StudyConfigurationService` 直接查询当前 snapshot 的门面注册表。显式函数选择、配置创建/切换及旧 `plan` 中显式 Newton/辐射状偏好均保留原算法；只有旧 `auto` 可按拓扑推荐。
候选较多时向用户展示目录中的 `differences`。通用 `ds_pf` / `ds_qsts` 可用 Normal/current_injection 检索；
**产品能力以当前 snapshot 目录为准**。当前机器目录与 fixture 已同步 `normal|current_injection|radial|newton`，
服务端去除算法值首尾空白并忽略 ASCII 大小写，通用静态与 QSTS 入口省略时使用 Normal，绑定模板则先保留源值。
完整参数更新可删除该字段，以 `userOverrides.algorithm=null` 冻结删除状态，静态 `ds_pf` 因此使用 Normal；
保留模板值属于显式传参，清空不恢复模板值。DSS 执行入口的省略值另可继承 DSS settings。
DSS execution/sequence 的 `para.solver` 已同步 `normal|radial|newton`，忽略 ASCII 大小写但不去除首尾空白，
缺省保持省略；normal/radial 强制对应算法并拒绝冲突，旧 newton 是可配合 Normal 或 Newton 的兼容矩阵路由。
无 solver 且显式 algorithm=radial 时走辐射状；其余按显式参数、DSS 源设置、Normal 默认值依次选择。
通用 QSTS 已登记完整输入、结果和条件；当前 Agent v5 技能与 manifest 同步其策略绑定、冻结、
投影、轨迹与保护合同，固定 QSTS 的 algorithm 参数由 ignoredParameters 隐藏。新增函数不自动新增工具或授权。
schema顶层defaults的有效值参加内部schema hash，并沿继承/side schema/门面身份传递；公共DTO仍不输出内部defaults字段。
有序多阶段研究按实际stage实例化选择项并冻结私有Data selector，Agent只提交卡片中精确的阶段结果ID；
实际RSS绑定使用 `stage_<index>_<publicName>`，不把数字开头或含点的selector直接作为RSS左值。
运行服务仍须重启加载匹配 binary 与新 snapshot；对话 Agent 不能绕过实际加载的目录。同步状态与验收见[引擎算法与产品配置对照](engine-solver-configuration.md)。
`algorithm` 选择算法，`solver` 选择 DSS 执行路由；Native MUMPS/MKL 等稀疏后端属于二进制构建能力，三者语义不同。

门面目录可声明 `ignoredParameters`（输入 ID → Struct 字段数组）；固定潮流函数通过目录忽略 `para.algorithm`，
通用函数保留其参数选择能力。服务校验字段存在、唯一、属于 Struct 且不与结果 selector 冲突，将非空声明计入门面 hash。
配置卡把被忽略字段标为 `visibleWhen/enabledWhen=never`；更新恢复其源基线或原省略状态，确认继续冻结该值，
不得暗示它在固定函数中生效。Agent 和前端都从目录/卡片合同读取该行为，不根据函数名硬编码字段规则。
配置服务按目录合同生成 revisioned 卡片；用户确认后由 `ManagedWorkflowService` 原子冻结合同、输入和 provisional run。

案例投影目录同时解析 `profileAliases` 的 `current_facade` 声明。已验证 base 的输入必须为当前门面的精确前缀，
扩展必须逐项覆盖剩余输入，唯一尾部 diagnostic 后移；结果及来源映射采用当前门面。别名链按依赖解析，
坏 base、未知字段、错误扩展和循环均失败关闭，不能覆盖已有 profile ID。仅旧 `dss_dynamic_plan_v1` 的指定
来源函数/projector/目标入口保留 30 输入、16 结果前缀；其他合同继续完整匹配。输出 `id` 与有序输入映射同时校验，
避免按位置解构时把不同表绑定到错误名称。原始目录与展开结果由同一次不可变快照重建，不扩展 Agent 权限。

脚本生成使用独立 `ScriptAuthor`，不注册聊天工具，也不复用对话 Agent 的授权面。generation/repair 请求只包含冻结合同、
冻结输入、同一组“RSS 必需语法优先、函数章节随后”的有界引擎文档和明确指令；外部模型传输失败按 `AGENT_MODEL_RETRY_MAX`
独立重试，不创建 attempt。每份成功返回的完整脚本先作为不可变 candidate artifact 持久化并记录父 attempt。结构合同在 adapter
之前拒绝错误函数/输入/结果绑定，并对两个及以上结果强制方括号解构；repair 候选若与父候选 hash 相同，仍保留审计 attempt 并消耗
修正预算，但以 `repair_contract_violated` 直接进入下一轮，不重复调用 tensoreval。

引擎失败分析由独立 `FailureAnalyzer` 边界提供，研究工作流和普通运行使用同一 prompt、有界 JSON 解析和日志证据校验，不与脚本生成/
repair 接口绑定。请求只接收当前脚本、可选冻结合同/输入、受控 diagnostic 和已脱敏 stdout/stderr；普通运行的合同/输入为空。
响应必须包含 summary、带 `stderr:` 引用的 facts/possibleCauses、unknowns 和 recommendations；禁止输出思维链、恢复脱敏内容或把推断写成事实。
两条执行路径都使用 30 秒上限的 best-effort 调用；超时、解析或 provider 失败只标记 unavailable，不覆盖已持久化日志、不改变 run 终态，也不阻断 repair。

## Persistence and audit

每次 tool call 都先写 durable `tool-call` 消息再通过 SSE 发布。脚本消息仅含摘要与有界 preview；全文不进入
prompt。运行保存实际 script artifact/hash、模型 hash、Agent bundle/skill refs 和 engine contract；分析与比较
同样保存来源快照。manifest/注册表双向测试阻止隐藏工具和陈旧工具。

HELICS 最终冻结确认保留在用户工作台及 REST，Agent 无确认工具。`ToolServices.cosim_run_authorized` 从当前请求消息计算，配置/历史消息/工具参数不能授予权限；只接受明确肯定的联仿启动命令（例如「启动联合仿真」「请运行联合仿真」），否则返回 `cosim_run_authorization_required`。研究和运行相关工具还逐项验证当前 session，用户在会话 A 传入会话 B 的 ID 统一返回 `not_found`。
