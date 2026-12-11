# 引擎算法与产品配置对照

本文记录 2026-12-09 的源码与目录审计及本轮机器合同修复，区分资源树当前合同和 zjudss 已加载 snapshot。产品可发现的门面、可编辑字段、
合法枚举与结果集合均由本次启动发布的不可变 snapshot 决定；引擎增加函数不会自动注册研究门面。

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

### 二进制能力

`algorithm`、DSS `solver` 与 Native MUMPS/MKL 稀疏后端分别控制算法、执行路由和编译能力。参数不能为缺少后端的
binary 补齐构建能力。Normal 与 Newton 均需要 Native 稀疏后端；TD/HELICS 保留兼容缺省 Newton。构建 `tensoreval` 必须关闭默认 features，并显式启用任务需要的后端与 AOE 功能，例如：

```bash
cargo build -p mems --release --no-default-features \
  --features tensoreval-cli,with_tsa,with_dsa,with_dsa_mumps,aoe-strategy --bin tensoreval
```

该命令在 eig-rs 目录执行；发布前仍需以实际 binary probe 和真实方法结果验证能力。

## 机器合同与消费端同步状态

2026-12-09 审计时发现通用 QSTS 未注册、算法仍是三值敏感枚举、DSS solver 缺少 normal 等缺口；
本轮已按引擎语义修复：

| 合同位置 | 本轮当前状态 |
|---|---|
| `functions.json` / `study_facades.json` | `ds_qsts` 33/34 参数已登记，门面 `id=qsts`、`family=qsts`；完整输入、结果及条件与固定 QSTS 一致 |
| `dataframes.json` 的通用、execution、sequence `algorithm` 卡 | 四值 `normal\|current_injection\|radial\|newton`，`caseInsensitive=true`；解析去除首尾空白并忽略 ASCII 大小写 |
| execution/sequence `solver` 卡 | `normal\|radial\|newton`，`caseInsensitive=true`；不去除首尾空白，缺省 `state=omitted` |
| 固定静态与固定 QSTS 门面 | `ignoredParameters={"para":["algorithm"]}`；参数卡隐藏并禁用该字段，模板源值保留 |
| zjudss 消费端 | 同步目录 fixture、算法空白归一化、通用 QSTS 的策略绑定/冻结/轨迹行为、Agent v5 技能与 manifest、前端运行标题 |

`backend/src/application/study_configuration_policy.rs` 依加载的枚举及 `caseInsensitive` 校验参数；
算法字段额外按引擎规则去除首尾空白，不对 solver 应用同样处理。前端与 Agent 搜索、`prepare_study`
均继续使用服务端 snapshot，不能绕过已加载的合同。

机器目录本轮验证为 33 个 DSA 函数、20 个门面、208 个 bundle、0 个完整性诊断，98 项 Python 测试通过。
这些结果证明资源树机器合同校验通过，不能据此宣称正在运行的服务已加载新目录或真实发布 lane 已通过。

## 官方案例资源与导入边界

2026-12-09的Sparrowzz资源树包含208个已发布bundle、64个未支持独立入口及576个模型片段。
本轮新增的CIM与北美低压网三例沿用 `dss_execution` profile，无需新增研究门面；固定参数同时包含
`solver=newton`、`algorithm=newton`、`line_model=exact`，不能被通用入口的Normal缺省值覆盖。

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
IEEE9500及四个DOCTechNote入口仍未发布，不能因底层对象已有部分支持就推断完整入口可执行。

上游证据位于所配置 `SPARROWZZ_DIR/dss/rssbundle` 下的 `README.md`、
`cim_ieee13_publication_evidence.md`、`lv_north_american_publication_evidence.md`、`wattvar_singleton_publication_evidence.md`、`civanlar_snapshot_publication_evidence.md` 及对应JSON。
ExpControl完整原始五段已接入，使用 `dss_execution`／`ds_execution_plan`，无新增门面。
单相动态仅单PV相对中性点、Daily／Static、固定续算步长；PreferQ、电流限幅、零Qmax及其他调度组合拒绝。
原生对标覆盖432000时点V/I/PQ、25最终节点及五段源／损耗；详见 `expcontrol_publication_evidence.md`。
本轮引擎运行时投影审计为208启用、0禁用；
这是上游证据。2026-12-10本项目另完成当前208/208真实ProcessEngine投影及8种profile代表运行；
实际身份与报告见[开发状态](development-status.md#2026-12-10-新案例消费端同步与真实投影验收)，自然语言完整旅程仍单独验收。
人工长测自动套件已补齐统一执行计划、径向静态潮流和多阶段研究，保留历史入口提示词；真实LLM全量结果仍单独验收，提示词与执行方式见
[测试手册](v4-tester-guide.md#321-可选的全部案例自然语言长测)。

## 部署与验收边界

1. 使用匹配的 binary 与资源树重启服务，完成 probe、目录校验和新 snapshot 发布。运行中的旧 snapshot 不热更新；
   旧配置/运行继续保留冻结合同，合同变化后的旧配置按现有失效/重试规则处理。
2. 在实际加载新 snapshot 的服务中验证目录发现与配置创建，检查四值、空白和大小写变体、非法值、固定函数忽略值、
   参数省略/模板覆盖/DSS settings 继承、solver 冲突、冻结与重跑。
3. 以真实 Parquet `summary.method` 证明实际算法；通用 QSTS 同时验收投影、轨迹、故障保护与策略结果，
   保留相应组合的拒绝断言。真实 LLM、候选发布和全量回归按各自实际报告记账。

本轮源码与目录同步不表示服务已重启或部署已生效；未执行的服务、真实 binary/snapshot 发布验证不记为通过。

## 审计证据

- eig-rs：`psa/src/dsa/parse/params.rs` 的 `PfSolver` 解析与默认值；`psa/src/dsa/pf/newton.rs` 的通用静态路由。
- eig-rs：`mems/src/ml/expr_df/frame_ops.rs` 的 `execution_solver_from_para`、通用 QSTS 分派及方法/轨迹/保护回归；
  `frame_ops/dsa/native_dss.rs` 的 sequence 路由；`frame_ops/strategy_tests.rs` 的通用 QSTS 策略方法与侧车回归。
- eig-rs：`sparrowzz/dss/docs/catalog/study_facades.json` 与 `dataframes.json` 的实际机器合同。
- zjudss：`backend/tests/fixtures/engine_resources/catalog/{study_facades,dataframes}.json`、
  `backend/src/application/study_configuration_policy.rs` 与 `backend/tests/study_configurations.rs` 的
  `generic_algorithm_enum_and_freezing_preserve_explicit_values_and_omission`。

目录验证结果见上文；消费端新增验证以本轮实际命令报告为准。2026-12-04 的既有验证结果保留在
[开发状态](development-status.md)，其三值合同是历史记录，不替代本轮新合同的部署与产品验收。

## 2026-12-10 DOC 1_1引擎版本要求

上游资源树增至209个bundle；新增DOC 1_1复用 `dss_execution`／`ds_execution_plan`，无新增门面。
需包含Relay DebugTrace批量下放、未采样Snapshot完整身份区域、故障工作点和原生ExecutionProfile几何默认修复的binary。
发布参数固定Newton／exact。可选 `zone_policy=native_snapshot` 仅单步、无计量采样的Snapshot，
只支持Reset／只读ZoneList；Take、Save、自动采样及负荷调整拒绝。普通静态／纯PSA几何默认保持既有合同。
已有208/208消费端投影记录不扩写为209/209；新增案例须在匹配引擎和新snapshot上验收。

## 2026-12-10 DOC 1_2资源增量

上游现为210个bundle，新增1_2沿用1_1匹配引擎、既有40表执行门面和Newton／exact冻结参数。
不增加新求解器、profile或schema；Snapshot未自动计量采样，空能量输出符合原始合同。
2_1涉及省略Open端子与保护后的开断计量边界，仍拒绝，不应通过改写源或删除计量绕过。
消费端须使用匹配binary并重启产生新snapshot，既有208/208验证记录不自动覆盖新增案例。


2026-12-10后续消费端验证已覆盖当前210/210案例及8类profile代表运行，包含DOC 1_1与1_2。执行输入树现已保留冻结Parquet字节，不再运行前覆盖line_model或重写列。此前增量段落保留历史口径；实际snapshot/binary及完整门禁边界见[最新状态](development-status.md#2026-12-10-明确代码缺陷修复与最终回归)。

## 2026-12-10 DOC 2_1匹配引擎要求

上游资源增至211个bundle。新增2_1仍为 `dss_execution`／40表，冻结Newton／exact，无新profile或schema字段。
必须使用包含本轮活动端子下放、开断计量区域、DOC分闸后重算及公开端口电压修复的tensoreval，
不能只复制资源沿用旧binary。缺省端子的未知控制/模式上下文仍拒绝，原始源不改写。
分闸后重算本轮仅验证无故障、无复杂控制的本地DOC被动矩阵Snapshot；不扩大混合保护或复杂故障合同。
native_snapshot仍只允许未采样单步Snapshot及Reset/ZoneList，Take／Save／自动采样和负荷调整拒绝。

## 2026-12-10 DOC 2_2匹配引擎要求

上游资源增至212个bundle；新增2_2仍为 `dss_execution`／40表，冻结Newton／exact，无新profile或schema字段。
引擎须包含故障母线引用规范绑定及相间故障保护重算修复；仅复制资源沿用旧binary会在p105／P105绑定处失败，
或只执行首批28个开断而缺少后续7个。正式门禁为35个实际动作、目标／端子和相对0／0.1秒时刻。
新增重算准入仅限被动矩阵Event Snapshot、单个从0投入且无退出的永久同母线LL故障，
本地全端子单次DOC／确定时限过流保护；Current还须无相／地曲线和非零瞬时定值，其余组合保留既有开断前工作点合同。
不扩大Fuse/Recloser、复杂控制、其他故障或外部策略组合。
未采样Snapshot的Take／Save／自动采样和积分限制保持；保护时刻不等同原生Snapshot时钟推进。

## 2026-12-10 Transmission候选能力边界

本轮没有新binary或bundle，上游仍212个发布入口。Transmission两入口尚无activeactor的无损ExecutionStudy映射，
完整A-Diakoptics还需要分区编排和可运行原生研究参考；首Snapshot虽可通过CLI，原生在100次迭代后未收敛。
Generator Model 3已有单Snapshot Newton能力，不能继续以历史Model 3拒绝解释完整案例未接入。
不通过忽略Actor设置、截段或改变原生算法／容差来声称官方完整研究通过；后续应单独设计Actor研究合同及对标。


## 2026-12-10 剩余入口扫描与运行边界

上游60项复扫没有发布新bundle，资源数量保持212；6项linked成功均不含Circuit bootstrap，不能作为独立网络执行。
RunVplot补官方主文件别名、SeasonTarget季节映射是下一轮优先验证方向，尚未通过正式数值与发布门禁；
Storage已有器件模型不等于InvControl DRC／VoltWatt已覆盖Storage，Celso仅Compile／CalcV也不能代替有控制的实际Solve。
VCCS／WindGen／DynamicEq越过Monitor首阻断后仍有模型缺口；Actor完整研究不能由串行忽略或截首Solve代替。
IEEE118／9500及NCIM Kundur在固定原生环境尚无收敛参考。不要把补充诊断副本的成功转成受支持案例或更改默认求解器。
见[60项证据及顺序](../../eig-rs/sparrowzz/dss/rssbundle/remaining60_scan_20261210.md)。本轮无新引擎配置或部署要求。


## 2026-12-10 新增两例与季节设置范围

上游资源增至214个bundle，RunVplot和基础SeasonTarget均复用dss_execution／40表与Newton／exact，无新schema字段。
RunVplot包内显式补充同字节官方主文件别名，不表示引擎会替任意输入寻找缺失主文件。
基础SeasonTarget须使用包含SeasonRating／SeasonSignal合法值校验、跨Clear保留和单步Snapshot范围检查的匹配tensoreval；
复制新资源沿用旧binary仍会拒绝这两个设置。允许范围仅无StorageController／EnergyMeter的单步Snapshot，原生季节过载CSV不生成。
年度完整轨迹存在储能即时动作与调压延时动作的共同采样／取消顺序缺口，继续拒绝；没有发布年度默认8760或全局季节储能映射。
见[基础案例与年度停止证据](../../eig-rs/sparrowzz/dss/rssbundle/season_base_publication_evidence.md)。没有新增服务配置或部署验收声明。

## 2026-12-10 Celso仍未发布

上游保持214个发布案例；Celso模型的路径／调用方研究／PV诊断开关小修候选虽可执行，
完整线路端口的近零PQ在固定门限下仍失败，原生自身端口残差也触及该量级。
相关候选已撤回，没有新增求解器参数、活动DataPath支持、PV debugtrace准入或发布引擎要求。
不要把诊断副本、节点电压通过或临时可运行bundle计为新增受支持案例；后续需数值稳定性／参考精度专项。
见[停止证据](../../eig-rs/sparrowzz/dss/rssbundle/celso_recheck_evidence.md)。本轮无服务配置或部署变更。


## 2026-12-11 214案例消费端验证

当前214个bundle均经真实ProcessEngine投影验证，8类profile代表运行通过，实际snapshot与binary身份见[开发状态](development-status.md#2026-12-11-214案例消费端同步验收)。新增四例均复用 `dss_execution`／40表／`ds_execution_plan`，无需新增门面、schema字段或参数卡；生产案例数量仍由启动snapshot决定。
匹配引擎已具备DOC动作／故障处理和基础季节设置所需能力；AOE策略包已同步为 `control_models`，当前binary的完整引擎门禁通过，见[修复记录](development-status.md#2026-12-11-aoe-control_models格式修复)。年度SeasonTarget、Celso和Transmission停止边界保持上文记录。
