# AOE 自定义控制策略

用于 QSTS（`ds_radial_qsts` / `ds_newton_raphson_qsts`）的第 34 个 AOE `strategy` 输入。策略包是不可变资源：
创建后只能通过新资源更新，不能原地修改。先使用 `search_engine_docs` 和 `read_engine_doc_section` 读取当前
引擎的 `aoe_custom_strategy` 与 `dataframe_schema_reference` 策略章节；本 skill 不能替代当前引擎文档。
eig-rs 的 RSDss 文档还提供两个可运行案例：`aoe_low_voltage_cap_qsts.rss`（只读咨询）和
`aoe_switch_control_qsts.rss`（开关写控制、延迟与重求解）。

## 策略包结构

```text
strategy/
├── manifest.json
├── points.csv
├── case.json
└── models/*.csv
```

- manifest 使用 `psa.aoe.strategy.bundle.v2`；`models` 是有序数组，顺序即加载顺序。
- 每个文件必须声明 SHA-256；模型 AOE ID 跨文件唯一，总数不超过 64。
- `case.json` 只作为哈希校验和复现身份，不覆盖研究的网络、solution 或 para。
- 上传入口接受单个 ZIP；Agent 通过 `create_strategy_bundle` 提交受控文本，由服务端生成 manifest 和
  canonical ZIP。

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
`0`。动作使用 `None`、`SetPoints`、`SetPoints2`。不要生成或假设支持 STATIC/EVENT 模式、非零事件超时、
cron/日历触发、带确认动作、可写局部变量、动态目标、全局名字/主机函数，以及 `_dt/_ddt/_err/_pub_t/_pub_v`
派生后缀；这些属于 PLCC 异步 `Dispatcher` 语义，PSA 会以 `aoe_strategy_invalid_input` 拒绝。故障与
`execution_trace` 也不能与策略同时启用。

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
- `delay_s` 可选，秒，有限非负；非 command 行必须留空或为 0。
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

- 显式设置 `solution.control_mode=TIME`（服务端会拒绝其他显式模式）；
- `fault` 输入为空；
- 不选择 `execution_trace`；
- 才可选择 `strategy_summary` / `strategy_step` 侧车结果。

未绑定策略时按原生 QSTS 运行，不能选择策略侧车。

## 工具流程

1. `list_strategy_bundles` 查看已有不可变策略包；`read_strategy_bundle` 读取 manifest、points 或模型文本。
2. 使用 `create_strategy_bundle` 提交 `displayName`、唯一 `alias`、有序模型 CSV、points CSV、可选 case
   文本和 1..4000 字说明。服务端做结构/路径/哈希校验，失败时按错误码修正后创建新资源。
3. 使用 `bind_study_strategy` 把策略包绑定到 QSTS 配置（或传 null 取消绑定）。需要准确的
   `expectedRevision`；最终确认仍由用户在研究卡按钮完成。
4. 运行结束后用 `list_result_datasets` / `read_result_dataset` / `run_result_analysis` 读取主结果和策略
   侧车；`strategy_step` 的 `row_kind` 区分 model/event/action。

定位错误时先检查 manifest/path/hash、points 必需列与 kind/command/delay、模型七列、事件 Timeout 和
事件/动作引用，再检查 TIME、fault 和 execution_trace 组合。引擎稳定错误族包括
`aoe_strategy_feature_disabled`、`aoe_strategy_not_enabled`、`aoe_strategy_unsupported_mode`、
`aoe_strategy_unsupported_combination`、`aoe_strategy_path_invalid`、`aoe_strategy_bundle_missing`、
`aoe_strategy_hash_mismatch`、`aoe_strategy_manifest_invalid`、`aoe_strategy_invalid_input`、
`aoe_strategy_unknown_target`、`aoe_strategy_ownership_conflict` 和 `aoe_strategy_evaluation_failed`；
它们才是权威语义诊断，不要用错误文本猜测所有权或目标。
