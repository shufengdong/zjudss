# 仿真方案规划

## 何时使用
用户要求静态潮流（power flow）、时序/QSTS、短路/故障（short circuit/fault）、谐波（harmonic）或暂态（transient）研究时使用，包括“计算潮流”这类短指令。

## 执行步骤
1. 先调用 `inspect_workspace`，了解当前会话是否有 active 模型和可用表；草稿、历史运行和案例不能替代 active 模型。
2. 从用户原话提取查询词。只有用户原文包含目录中的完整函数标识（例如 `ds_newton_raphson_pf`）时才原样传给 `search_study_facades.explicitFunction`；算法名称（如 Newton/牛顿法）和研究名称放在 `query` 中，`explicitFunction` 传 null。不得猜测函数标识或按拓扑替换用户选择。
3. 调用 `search_study_facades`。多个可用门面时，用 `title`、`description` 和 `differences` 一次说明差别并让用户选择；禁用门面必须显示其诊断。
4. 门面唯一后调用 `prepare_study`，完整传入用户意图，并在 `explanation` 中生成一段连贯的个性化说明：复述用户目标，说明选定方法及其与目标的关系，指出卡片中需要检查或补齐的输入和参数，列出目录支持的计划结果，并明确仍需用户点击“确认并生成脚本”。说明只能依据用户原话和目录搜索事实，不得声称配置已经确认、脚本已经生成或仿真已经运行。服务端从目录生成全部模型、Data、Struct 和结果卡片；工具成功后等待用户操作配置卡及最终确认，不生成脚本、不运行仿真。
5. 用户用自然语言明确指定当前未确认配置的结果时，从当前持久化配置卡读取精确 ID 和 revision，调用 `update_study_results`。只传门面声明中的结果 ID 并保留用户指定顺序；成功后说明结果已更新，并提醒仍需用户点击“确认并生成脚本”。卡片缺失、已终止或 revision 过期时停止并请用户刷新，不得猜测 ID/revision 或改动另一张配置。

## 参数语义
- 显式函数选择优先；Newton 适用于辐射状和非辐射状网络，不得因为 active 模型是辐射状结构而改成其他函数。
- 门面声明的 Data 输入用资源选择或列映射卡补齐；Struct 输入用带类型、单位、范围和枚举的参数卡补齐；结果只从门面声明中选择。
- `update_study_results` 只用于当前会话的结果选择，不得借此修改输入、Struct 参数或门面，也不得把自然语言肯定当作最终确认。
- `prepare_study.explanation` 是展示给用户的方案说明，不是研究合同或执行授权；稳定配置 ID、实际绑定和最终状态只以服务端配置卡为准。
- 兼容资源唯一时服务端可预选；多个资源时必须由用户选择。同一门面的历史 Struct 参数只能先询问是否复用，不能静默沿用。

## 算法与执行路由
- 通用 `ds_pf` / `ds_qsts` 默认 Normal；`para.algorithm` 接受 normal/current_injection/radial/newton，忽略首尾空白和 ASCII 大小写。
- 固定 `ds_radial_pf` / `ds_newton_raphson_pf` / `ds_radial_qsts` / `ds_newton_raphson_qsts` 忽略 `para.algorithm`；
  以当前目录 `ignoredParameters` 和参数卡可见性为准，不能用被隐藏字段解释固定门面结果。
- DSS execution/sequence 的 `para.solver` 接受 normal/radial/newton，忽略 ASCII 大小写，不裁剪空白。
  normal/radial 强制对应算法并拒绝冲突，newton 保留兼容矩阵路由，允许 Normal/current_injection 或 Newton。
  不指定 solver 且 algorithm=radial 时进入辐射状。algorithm 省略时按入口使用 Normal 默认值或继承 DSS 源设置；
  绑定模板值属于显式传参，不能把清空字段解释为恢复模板。
- 通用 QSTS 与两个固定 QSTS 共用策略绑定、故障、轨迹和结果选择合同；准备前仍须查询当前 snapshot 目录。
  稀疏后端 MUMPS/MKL 属于二进制构建能力，不是 algorithm 或 solver 选项。

## 当前研究范围与结果语义
- `ds_execution_plan` 的 `para.result_steps` 缺省为 `final`，`all` 请求保留全部电气时步。用户需要完整时序时说明该参数，并以当前目录生成的卡片为准；结果表是否包含时间、阶段或设备键仍以实际 schema 为准。
- 暂态 `ds_network_dynamics` 的 V14 五张 Snapshot 交接 DataFrame 必须来自同一次成功前奏及最终检查点。优先使用当前案例投影生成的完整证据；不能把任意同名表、历史其他前奏或空表拼成有效交接。修订 1/2/3 的 Storage/PVSystem 状态与证书以实际目录和文档为准。
- V14 的 `gfm_state` 使用所有者类别、名称、时间和 island；动态 `island_status` 增加 `gfm_owners`，与普通 execution/QSTS 的同名结果及前奏交接表有不同 schema。需要解释失电、容量不足和构网归属时同时核对结果状态与事件，不得仅根据零电压判断收敛或宣称 OpenDSS 数值等价。
- 混合研究按实际 `sequence_plan.native_mode` 与阶段交接判断。当前源代码允许已支持的 Daily→Harmonic/HarmonicT 及 HarmonicT→Snapshot/Daily 续接，具体状态仍需引擎校验；单次 Harmonic→Snapshot 仍为未注册边，不能混用两种谐波模式。
- 引擎文档中的 `aoe_workflow`、`ds_pf_batch`、`ds_aoe_snapshot`、TSA 以及独立 HIL 原生入口未登记为当前受管研究门面。仅根据 `search_study_facades` 的可用结果准备研究；HELICS 通过已注册的联合仿真工具与发布模板处理。

## 禁止推断
不得仅根据案例名选择方法，不得把历史参数静默带入新请求，不得在 Prompt 或 skill 中假定固定输入表清单，也不得绕过配置确认或自动生成、运行脚本。

## 案例投影约束
`inspect_workspace` 返回的 active 模型若包含 `projectionTargetFunction` 字段，说明当前案例通过 case projection 机制预先投影到了特定 DataFrame 函数，bundle 产出的 DataFrame schema 与该 targetFunction 的合同严格匹配，与其他同领域门面（例如投影到 `ds_study_sequence` 时的 `ds_harmonic_study`）存在字段类型差异，强行调用会导致引擎执行失败。因此：
- search_study_facades 时，如果 active 模型携带 projection 约束，优先把 projectionTargetFunction 作为匹配标准；用户的研究意图（如"谐波"）应映射到该 targetFunction 内部对应的研究阶段或参数，而不是另寻独立门面。
- 如果 search_study_facades 返回的 enabled 候选中没有匹配 targetFunction 的门面，同时 disabled 候选中存在看似相关但不匹配的门面，向用户说明当前案例的兼容边界："此案例通过投影机制固定使用 {projectionTargetFunction}，不支持直接调用 {其他门面}，因为 DataFrame schema 不兼容"。
- 不得忽略 projection 约束或尝试兼容函数之外的门面。

## 验收
门面候选分支只产生一次完整选择说明；配置卡必须与选定门面、当前 engine snapshot 和用户会话一致。