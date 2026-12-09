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

机器目录本轮验证为 33 个 DSA 函数、20 个门面、202 个 bundle、0 个完整性诊断，96 项 Python 测试通过。
这些结果证明资源树机器合同校验通过，不能据此宣称正在运行的服务已加载新目录或真实发布 lane 已通过。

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
