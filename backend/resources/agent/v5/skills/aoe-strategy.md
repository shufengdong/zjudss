# AOE 自定义控制策略

用于 QSTS（`ds_qsts` / `ds_radial_qsts` / `ds_newton_raphson_qsts`）的第 34 个 AOE `strategy` 输入。策略包是不可变资源：
创建后只能通过新资源更新，不能原地修改。先使用 `search_engine_docs` 和 `read_engine_doc_section` 读取当前
引擎的 `aoe_custom_strategy` 与 `dataframe_schema_reference` 策略章节；本 skill 不能替代当前引擎文档。
eig-rs 的 RSDss 文档还提供两个可运行案例：`aoe_low_voltage_cap_qsts.rss`（只读咨询）和
`aoe_switch_control_qsts.rss`（开关写控制、延迟与重求解）。

`ds_qsts` 默认 Normal，`para.algorithm` 可选 normal/current_injection/radial/newton，忽略首尾空白和 ASCII 大小写。
固定 QSTS 门面忽略该字段；按当前目录的 `ignoredParameters` 隐藏参数，不用它切换固定门面的算法。
三个 QSTS 门面都支持省略策略的 33 输入和绑定策略的 34 输入，结果选择、故障与轨迹约束相同。

## 策略包结构

```text
strategy/
├── manifest.json
├── points.csv
├── case.json（可选）
└── aoes/*.csv
```

- manifest 使用唯一 schema `psa.aoe.strategy.bundle`、`schema_version=1` 和 `policy_version=1`；
  `points` 必需，`control_models` 是非空有序数组，顺序即加载顺序。旧 `models` 字段、新旧字段混用、
  `.v1`/`.v2` schema、`files` 映射和未知字段被拒绝；服务端生成模型路径使用 `aoes/`。
- 每个文件必须声明 SHA-256；模型 AOE ID 跨文件唯一，总数不超过 64。
- `case` 可省略；存在时只作为哈希校验和复现身份，不覆盖研究的网络、solution 或 para。
- 上传入口接受单个 ZIP；Agent 通过 `create_strategy_bundle` 提交受控文本，由服务端生成 manifest 和
  canonical ZIP。工具参数 `models` 与资源摘要的 `models` 保持现有语义，服务端映射为包内的 `control_models`。

## 模型 CSV

每行必须恰好 7 列，按四个块组织：模型元信息、局部变量、事件、动作。空字段和最后的保留列也占列数；
含逗号的表达式按 CSV 规则加引号。

| 块 | 七列含义 |
|---|---|
| 模型 | AOE ID、Enabled、名称、Trigger Type、Trigger Parameter、Variable Definition、保留空列 |
| 局部定义 | AOE ID、Variable Definition、其余五个空列 |
| 事件 | AOE ID、event ID、Name、Type、Timeout(ms)、Expression、保留空列 |
| 动作 | AOE ID、Source and Target Node、Name、Fail Mode、Type、Action Parameters1、Action Parameters2 |

RSDss/PSA 采用严格同步 `SyncAoe`，发布范围是 `Event_Drive` 和 `Simple_Repeat`；`Timeout(ms)` 必须为
`0`。动作使用 `None`、`SetPoints`、`SetPoints2`。研究的 `solution.control_mode` 支持 TIME、STATIC、EVENT；
不要把这些求解模式与 AOE 触发类型混淆。不要生成非零事件超时、
cron/日历触发、带确认动作、可写局部变量、动态目标、全局名字/主机函数，以及 `_dt/_ddt/_err/_pub_t/_pub_v`
派生后缀；这些属于 PLCC 异步 `Dispatcher` 语义，PSA 会以 `aoe_strategy_invalid_input` 拒绝。
启用策略时可组合故障与 `execution_trace`；故障/保护优先，策略动作生命周期以 `strategy_audit` 为准。

## points.csv

`kind` 和 `element` 两列必须存在；其余列按名匹配、顺序不限，服务端也会执行基本结构校验：

```csv
alias,kind,element,phase,command,delay_s
load_v,bus_vmag,loadbus,avg,false,
cap,capacitor_states,Capacitor.cap1,,true,60
```

- `alias` 可选；省略时引擎按物理目标生成稳定别名。Agent 应显式提供 alias，最长 128 字节，形式为
  `[A-Za-z_][A-Za-z0-9_]*`，大小写不敏感唯一，不能是数字地址（如 `1`、`_1`）或保留后缀。
- `Enabled` 接受 `TRUE/FALSE` 或 `1/0`；Trigger Type 大小写和 `_`/`-` 不敏感。
- `phase` 可选：`avg`、`max`、`total`、`all` 或单相 `a/b/c/n/1/2/3`；是否允许取决于 kind。
- `terminal` 可选：bus 点禁止，支路点只能 1 或 2，其他设备从 1 开始；`winding` 仅 `regulator_tap` 使用。
- `command` 可选，接受 `true/false`、`1/0`、`yes/no`；只有可写 kind 可以标记为 command。
- `delay_s` 可选，秒，有限非负；非 command 行必须留空，不能显式填写 0。
- `element` 使用 `Class.name` 可消除跨设备类同名歧义；短名歧义会被拒绝。

可写 kind 只有 7 种：`capacitor_states`、`regulator_tap`、`switch_state`、`line_state`、
`storage_p_cmd`、`ibr_p_cmd`、`ibr_q_cmd`。24 种 kind、单位/方向、phase 规则和允许的 `Class.` 前缀以
当前引擎 `aoe_custom_strategy` 文档为准：

| 类别 | kind |
|---|---|
| 母线 | `bus_vmag`、`bus_vang_deg` |
| 支路 | `branch_p`、`branch_q`、`branch_i`、`branch_p_loss`、`branch_q_loss` |
| 负荷/发电/IBR/源 | `load_p`、`load_q`、`generator_p`、`generator_q`、`ibr_p`、`ibr_q`、`source_p`、`source_q` |
| 储能 | `storage_p`、`storage_soc`、`storage_p_cmd` |
| 控制 | `capacitor_states`、`regulator_tap`、`switch_state`、`line_state`、`ibr_p_cmd`、`ibr_q_cmd` |

写目标所有权、端口、phase、设备形态和限幅仍由引擎最终校验；不要通过重复 alias 或近似设备名绕过。

## 研究约束

启用策略前，研究必须：

- 显式设置 `solution.control_mode` 为 TIME、STATIC 或 EVENT，OFF、缺省或非法模式拒绝；
- 按需选择 `strategy_summary` / `strategy_step` / `strategy_audit` 运行时侧车；
- 可以绑定非空 `fault`，也可同时选择 `execution_trace`；原生无策略路径仍拒绝 fault 与 trace 组合。

未绑定策略时按原生 QSTS 运行，不能选择上述三类运行时侧车。
`strategy_source` 单独按需选择，无策略时返回固定类型的零行表；不能按运行时侧车的启用条件禁用它。

## 产品入口与引擎扩展边界

zjudss 当前以单个稳定策略资源 ID 绑定本地 canonical ZIP；不接受客户端目录、显式服务器根、URL 或命令。
引擎文档的多行来源表、strategy_id、远程 HTTPS、strategy_root 是引擎能力，不等同于 Agent 已获对应输入权限。
Rust projected stream 和 continuation/checkpoint 也不是本应用工具；不能承诺跨进程恢复或主动构造这些入口。
使用旧 schema 或旧 `models` manifest的包须按当前合同重新发布新资源，不能修改已发布包或静默改写其 hash。

## 工具流程

1. `list_strategy_bundles` 查看已有不可变策略包；`read_strategy_bundle` 读取 manifest、points 或模型文本。
2. 使用 `create_strategy_bundle` 提交 `displayName`、唯一 `alias`、有序模型 CSV、points CSV、可选 case
   文本和 1..4000 字说明。服务端做结构/路径/哈希校验，失败时按错误码修正后创建新资源。
3. 使用 `bind_study_strategy` 把策略包绑定到 QSTS 配置（或传 null 取消绑定）。需要准确的
   `expectedRevision`；最终确认仍由用户在研究卡按钮完成。
4. 运行结束后用 `list_result_datasets` / `read_result_dataset` / `run_result_analysis` 读取主结果和策略
   侧车；`strategy_step` 的 `row_kind` 区分 model/event/action，并有 `strategy_id`。`strategy_audit` 记录
   requested/pending/applied/unchanged/canceled/failed/skipped 状态及跨步稳定 command_id；`strategy_source`
   记录 schema/policy、manifest hash 和安全来源收据，不代替运行时 continuation 身份。

定位错误时先检查 manifest/path/hash、points 必需列与 kind/command/delay、模型七列、事件 Timeout 和
事件/动作引用，再检查显式控制模式及故障/保护诊断。引擎稳定错误族包括
`aoe_strategy_feature_disabled`、`aoe_strategy_not_enabled`、`aoe_strategy_unsupported_mode`、
`aoe_strategy_unsupported_combination`、`aoe_strategy_path_invalid`、`aoe_strategy_bundle_missing`、
`aoe_strategy_hash_mismatch`、`aoe_strategy_manifest_invalid`、`aoe_strategy_invalid_input`、
`aoe_strategy_unknown_target`、`aoe_strategy_ownership_conflict` 和 `aoe_strategy_evaluation_failed`；
它们才是权威语义诊断，不要用错误文本猜测所有权或目标。
