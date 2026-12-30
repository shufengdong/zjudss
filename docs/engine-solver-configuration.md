# 引擎算法与产品配置对照

本文对照引擎直接调用能力、机器目录与 zjudss 消费端配置合同，区分资源树当前合同和已加载 snapshot。产品可发现的门面、可编辑字段、合法枚举与结果集合均由启动时发布的不可变 snapshot 决定；引擎增加函数不会自动注册研究门面。

## 引擎直接调用能力

| 入口 | 算法选择 | 未指定时的行为 |
|---|---|---|
| `ds_pf` | `para.algorithm=normal\|current_injection\|radial\|newton`，去除首尾空白并忽略 ASCII 大小写 | Normal 电流注入 |
| `ds_qsts` | 与 `ds_pf` 相同 | Normal 电流注入 |
| `ds_radial_pf` / `ds_radial_qsts` | 函数固定为辐射状前推回代法 | 忽略 `para.algorithm` |
| `ds_newton_raphson_pf` / `ds_newton_raphson_qsts` | 函数固定为完整 Newton | 忽略 `para.algorithm` |
| DSS execution/sequence | `para.solver` 选择路由，`para.algorithm` 在兼容范围内选择算法 | 未指定路由时按算法及 DSS 源 settings 解释，见下表 |

`normal` 与 `current_injection` 表示同一算法，因此四个字符串对应三种算法。实际结果 `summary.method` 采用
`current_injection`、`radial` 或 `newton`；不能因参数传了 `normal` 就期待结果写成 `normal`。
固定函数不通过参数改换算法；不适用的拓扑或模型由引擎校验，不自动切换函数。

`ds_qsts` 已提供结果投影、执行轨迹、故障保护与 AOE 策略路径，具体组合仍受相应引擎合同约束；新增通用函数不解除
现有 fault、trace、控制模式或策略校验，也不自动扩展 zjudss 的策略绑定或结果选择权限。

### DSS 执行路由与源设置

| 显式 `para.solver` | 可配合的 `para.algorithm` | 行为 |
|---|---|---|
| `normal` | 省略、`normal`、`current_injection` | 强制 Normal，覆盖 DSS 源算法；与 radial/newton 冲突时报错 |
| `radial` | 省略、`radial` | 强制辐射状；与 Normal/Newton 冲突时报错 |
| `newton` | 省略、`normal`、`current_injection`、`newton` | 兼容矩阵路由；显式算法优先，省略时保留 DSS 源算法设置；与 radial 冲突时报错 |
| 省略 | 四个合法算法字符串或省略 | 显式 radial 选择辐射状路由，其余进入兼容矩阵路由；显式算法优先，均未指定时继承源设置 |

`para.solver` 的三个字符串忽略 ASCII 大小写但不去除首尾空白；参数卡默认 `state=omitted`，不能自动填
`newton`，以保留省略 solver 时显式 radial 的路由。冲突由引擎返回 `TENSOREVAL.DSS.EXECUTION.SOLVER_INVALID`。
旧 `solver=newton` 是执行路径的兼容名称，不能据此断言实际数值算法一定是 Newton。

这里的 DSS 源 settings 与 Struct 参数模板是两种来源。产品绑定模板且保留 `algorithm` 值时，该值会成为显式参数；
配置卡选择“未指定”会从有效参数中删除字段并冻结删除覆盖，不会恢复模板值。静态通用入口省略后默认 Normal，
DSS 执行入口还需结合上表解释源继承。详见 [HTTP/SSE 契约](api-design.md) 的研究配置合同。

### 执行计划时步与 V14 暂态交接

`execution_inputs.para.result_steps` 是区分大小写的枚举，缺省 `final` 交付末步，`all` 保留全部电气时步，流式与权威缓冲执行路径使用同一选择。服务端依据目录默认值和参数卡冻结实际选择；读取结果时应依据实际表的时间、epoch 和稳定键。

V14 的五个交接输入来自同一次成功 Snapshot 前奏及最终检查点。修订 1 允许旧单 Storage 所有者，修订 2 支持多个 Storage，修订 3 增加 PVSystem 运行状态。动态 `gfm_state` 追加 `island`，动态 `island_status` 追加 `gfm_owners`，使用独立 `result_frames.network_dynamic_v14_island_status`；前奏及普通 execution/QSTS 的同名表仍按原十五列合同校验。构网模型 `psa_gfm_approx_v1` 的状态及终止原因按当前目录解释，数值资格以独立证据为准。

`ds_study_sequence` 的阶段准入使用实际 `native_mode`。当前 `psa/src/dsa/parse/dss_import/sequence/import.rs` 的 `registered_transition` 允许 Daily→Harmonic/HarmonicT、HarmonicT→Snapshot/Daily；单次 Harmonic→Snapshot 仍返回 `PSA.DSS.STUDY_SEQUENCE.TRANSITION_UNSUPPORTED`。阶段准入后的活动端子、控制状态及实际检查点仍须通过引擎验证。真实拒绝回归使用独立的显式 Harmonic 研究，避开已登记的 HarmonicT 续接和无关的活动端子诊断。

上游直接调用的 `aoe_workflow`、`ds_pf_batch`、`ds_aoe_snapshot` 和 TSA 入参没有登记在受管研究门面。HIL 的保护、远端控制器和实时循环使用独立 `tensoreval-hil`；HELICS 联合仿真使用 `tensoreval-helics` 的应用 QSTS 合同。当前项目通过目录和已注册工具发现实际可用能力。

### 二进制能力

`algorithm`、DSS `solver` 与 Native MUMPS/MKL 稀疏后端分别控制算法、执行路由和编译能力。参数不能为缺少后端的
binary 补齐构建能力。Normal 与 Newton 均需要 Native 稀疏后端；TD/HELICS 保留兼容缺省 Newton。构建 `tensoreval` 必须关闭默认 features，并显式启用任务需要的后端与 AOE 功能，例如：

```bash
cargo build -p mems --release --no-default-features \
  --features tensoreval-cli,with_tsa,with_dsa,with_dsa_mumps,aoe-strategy --bin tensoreval
```

该命令在 eig-rs 目录执行；发布前仍需以实际 binary probe 和真实方法结果验证能力。

## 机器合同与消费端同步状态

以下通用算法、DSS solver 与固定门面合同已按引擎语义同步：

| 合同位置 | 当前状态 |
|---|---|
| `functions.json` / `study_facades.json` | `ds_qsts` 33/34 参数已登记，门面 `id=qsts`、`family=qsts`；完整输入、结果及条件与固定 QSTS 一致 |
| `dataframes.json` 的通用、execution、sequence `algorithm` 卡 | 四值 `normal\|current_injection\|radial\|newton`，`caseInsensitive=true`；解析去除首尾空白并忽略 ASCII 大小写 |
| execution/sequence `solver` 卡 | `normal\|radial\|newton`，`caseInsensitive=true`；不去除首尾空白，缺省 `state=omitted` |
| 固定静态与固定 QSTS 门面 | `ignoredParameters={"para":["algorithm"]}`；参数卡隐藏并禁用该字段，模板源值保留 |
| zjudss 消费端 | 同步目录 fixture、算法空白归一化、通用 QSTS 的策略绑定/冻结/轨迹行为、Agent v5 技能与 manifest、前端运行标题 |

`backend/src/application/study_configuration_policy.rs` 依加载的枚举及 `caseInsensitive` 校验参数；
算法字段额外按引擎规则去除首尾空白，不对 solver 应用同样处理。前端与 Agent 搜索、`prepare_study`
均继续使用服务端 snapshot，不能绕过已加载的合同。

2026-12-11 历史机器目录审计为 33 个 DSA 函数、20 个门面、0 个完整性诊断，98 项 Python 测试通过。当前案例、门面和 profile 数量以启动 snapshot 动态发现，实际验收身份及报告见 [当前验证基线](development-status.md#当前验证基线)。

## 官方案例资源与导入边界

以下记录对应 2026-12-10 发布审计。Sparrowzz 资源树的官方案例包含 CIM IEEE13、北美低压网 Master/SecPar、单 PV Watt-Var、Civanlar 等入口（历史审计为 208 个已发布 bundle、64 个未支持独立入口、576 个模型片段；当前数量以启动 snapshot 动态发现为准）。CIM 与北美低压网三例沿用 `dss_execution` profile，无需新增研究门面；固定参数同时包含 `solver=newton`、`algorithm=newton`、`line_model=exact`，不能被通用入口的 Normal 缺省值覆盖。

| 官方源入口 | 原生数值验证范围 | 默认相电压目标 |
|---|---|---|
| `Examples/CIM/IEEE13_CDPSM.dss` | 两阶段各57节点、24绕组相端口及控制／储能；中性点650.4由消费者恢复 | 最终56行 `bus_phase` |
| `IEEETestCases/LVTestCaseNorthAmerican/Master.dss` | 1170节点、70台变压器420个物理相端口V/I/PQ、源功率及损耗 | 1170行 `bus_phase` |
| `IEEETestCases/LVTestCaseNorthAmerican/SecPar.dss` | 同上，独立原生参考 | 1170行 `bus_phase` |
| `Examples/InverterModels/PVSystem/InvControl/watt-pf_watt-var/dss/SnapShot_wattvar.dss` | 原始点及十二个VARMAX变体，各3节点；静态／执行计划双入口比较V、PV／源功率和损耗 | 3行 `bus_phase` |
| `Examples/civinlar model/civanlar.dss` | 裸Solve／显式模式反例，各51节点、114线路相端口及16控制；真实Normal使用状态API | 51行 `bus_phase` |

单PV Watt-Var是原始无Solve模型的显式Snapshot，沿用 `dss_static_newton_v1`／
`ds_newton_raphson_pf` 和 `exact`，不使用执行计划profile。只有唯一三相PV、唯一启用InvControl、
无Storage的VARMAX子集扩展准入；单成员VARAVAL和新QSTS仍拒绝。

Civanlar原始声明模型在显式Snapshot请求下使用 `project_dss_snapshot_execution_plan`／
`dss_snapshot_execution`，仍执行40表 `ds_execution_plan`。普通计划导入不默默补Solve；
调用方裸Solve与显式Mode赋值会产生不同控制终态，不能等价替换。

输出资源名称遵循manifest的 `projection.results[].binding`。上述行数针对各案例冻结的默认最终
相电压结果；完整阶段及端口由PSA消费者验证，不意味着默认bundle同时导出了这些详细结果。
低压网的物理端口来自 `branch_flow`，不是专用Delta线圈表；不外推保护、网状计量或CIM XML导出。

新引擎允许初始Open/Close后声明无关对象和求解设置，目标必须已声明；同目标布局／Like等
非enabled后写仍返回 `PSA.DSS.EXECUTION.STATE_REPLAY_ORDER_UNREPRESENTABLE`。
执行计划按源位置处理启停与后写enabled覆盖，单execution profile仍拒绝独立启停生命周期。
LineCode快照保留仅覆盖无单位纯序分量且无复制／几何历史的组合；未支持引用不降级为默认值。
该次审计时 IEEE9500 及四个 DOCTechNote 入口尚未发布；DOC 的后续接入见下文 12 月 11 日历史记录。完整入口支持以当前发布清单为准。

上游证据已归档至 [馈线与微网](../../eig-rs/sparrowzz/dss/rssbundle/docs/evidence/feeders.md)、[PV 控制与限流](../../eig-rs/sparrowzz/dss/rssbundle/docs/evidence/pv-controls.md) 及 [机器证据索引](../../eig-rs/sparrowzz/dss/rssbundle/docs/evidence-files.md)。
ExpControl完整原始五段已接入，使用 `dss_execution`／`ds_execution_plan`，无新增门面。
单相动态仅单PV相对中性点、Daily／Static、固定续算步长；PreferQ、电流限幅、零Qmax及其他调度组合拒绝。
原生对标覆盖432000时点V/I/PQ、25最终节点及五段源／损耗；详见上述 PV 控制主题记录中的 ExpControl 证据。
该次引擎运行时投影审计为 208 启用、0 禁用；当前 zjudss 消费端验收见 [当前验证基线](development-status.md#当前验证基线)。自然语言完整旅程仍单独验收。
人工长测自动套件已补齐统一执行计划、径向静态潮流和多阶段研究，保留历史入口提示词；真实LLM全量结果仍单独验收，提示词与执行方式见
[测试手册](v4-tester-guide.md#321-可选的全部案例自然语言长测)。

## 部署与验收边界

1. 使用匹配的 binary 与资源树重启服务，完成 probe、目录校验和新 snapshot 发布。运行中的旧 snapshot 不热更新；
   旧配置/运行继续保留冻结合同，合同变化后的旧配置按现有失效/重试规则处理。
2. 在实际加载新 snapshot 的服务中验证目录发现与配置创建，检查四值、空白和大小写变体、非法值、固定函数忽略值、
   参数省略/模板覆盖/DSS settings 继承、solver 冲突、冻结与重跑。
3. 以真实 Parquet `summary.method` 证明实际算法；通用 QSTS 同时验收投影、轨迹、故障保护与策略结果，
   保留相应组合的拒绝断言。真实 LLM、候选发布和全量回归按各自实际报告记账。

源码与目录同步不表示服务已重启或部署已生效；未执行的服务、真实 binary/snapshot 发布验证不记为通过。

## 审计证据

- eig-rs：`psa/src/dsa/parse/params.rs` 的 `PfSolver` 解析与默认值；`psa/src/dsa/pf/newton.rs` 的通用静态路由。
- eig-rs：`mems/src/ml/expr_df/frame_ops.rs` 的 `execution_solver_from_para`、通用 QSTS 分派及方法/轨迹/保护回归；
  `frame_ops/dsa/native_dss.rs` 的 sequence 路由；`frame_ops/strategy_tests.rs` 的通用 QSTS 策略方法与侧车回归。
- eig-rs：`sparrowzz/dss/docs/catalog/study_facades.json` 与 `dataframes.json` 的实际机器合同。
- zjudss：`backend/tests/fixtures/engine_resources/catalog/{study_facades,dataframes}.json`、
  `backend/src/application/study_configuration_policy.rs` 与 `backend/tests/study_configurations.rs` 的
  `generic_algorithm_enum_and_freezing_preserve_explicit_values_and_omission`。

目录验证结果见上文；消费端验证以当次实际报告为准，历史三值合同记录不再作为现行合同，部署与产品验收按当前四值合同执行。

## 2026-12-11 历史案例与停止边界

2026-12-10/12-11 上游资源从 208 增至 214 个发布 bundle（数量随启动 snapshot 动态发现）：DOC 1_1、DOC 1_2、DOC 2_1、DOC 2_2、RunVplot 与基础 SeasonTarget 均复用 `dss_execution`／40 表／`ds_execution_plan` 与 Newton/exact，无新增研究门面、schema 字段或参数卡；消费端以 214/214 真实 ProcessEngine 投影与 8 类 profile 代表运行验收（见[当前验证基线](development-status.md#当前验证基线)）。

- **DOC 1_1/1_2/2_1/2_2**：需包含 Relay DebugTrace、未采样 Snapshot 完整身份区域、故障工作点、原生 ExecutionProfile 几何默认、活动端子/开断计量区域/分闸重算/公开端口电压、故障母线大小写规范绑定及相间故障保护重算修复的匹配 binary。`zone_policy=native_snapshot` 仅允许单步、无计量采样的 Snapshot 及 Reset/只读 ZoneList，拒绝 Take/Save/自动采样和负荷调整；2_2 重算仅限被动矩阵 Event Snapshot、单个从0投入且无退出的永久同母线 LL 故障、本地全端子单次 DOC/确定时限过流保护（Current 还须无相/地曲线及非零瞬时定值），其余组合保留既有开断前工作点合同，不扩大 Fuse/Recloser、复杂控制、其他故障或外部策略。
- **RunVplot / SeasonTarget**：RunVplot 只在隔离输入包补充同字节官方主文件别名，不表示引擎自动修复任意缺失入口；基础 SeasonTarget 需要含 SeasonRating/SeasonSignal 合法值校验、跨 Clear 保留和单步 Snapshot 范围检查的匹配 binary，仅允许无 StorageController/EnergyMeter 的单步 Snapshot（不生成原生季节过载 CSV）。年度跨控制器控制队列（储能即时动作、调压延时、重采样取消）未闭合，继续拒绝，不发布年度默认 8760/全局季节储能映射。
- **Transmission / Celso / 剩余入口**：Transmission 缺无损 activeactor/ExecutionStudy 映射，首 Snapshot 原生 100 次迭代未收敛，不能忽略 Actor、截段或改变算法/容差；Celso 路径/BatchEdit 小修候选仍因线路端口近零 PQ 固定门限与原生残差失败，已撤回，不作为新增案例；60 项复扫中 linked 成功均无 Circuit bootstrap，Storage InvControl DRC/VoltWatt、VCCS/WindGen/DynamicEq、IEEE118/9500/NCIM 等仍因模型缺口或无收敛参考保持未支持。
- **上游证据**：见 [当前发布清单](../../eig-rs/sparrowzz/dss/rssbundle/docs/README.md) 和 [12 月发布与复核记录](../../eig-rs/sparrowzz/dss/rssbundle/docs/history/publication-2026-12.md)，详细机器证据见 [索引](../../eig-rs/sparrowzz/dss/rssbundle/docs/evidence-files.md)。
