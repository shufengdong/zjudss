# AOE 自定义控制策略

用于 QSTS（`ds_radial_qsts` / `ds_newton_raphson_qsts`）的第 34 个 AOE `strategy` 输入。策略包是不可变资源：
创建后只能通过新资源更新，不能原地修改。先使用 `search_engine_docs` 和 `read_engine_doc_section` 读取当前
引擎的 `aoe_custom_strategy` 与 `dataframe_schema_reference` 策略章节；本 skill 不能替代当前引擎文档。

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

每行必须恰好 7 列，按四个块组织：模型元信息、局部变量、事件、动作。发布范围是
`Event_Drive` / `Simple_Repeat`；动作使用 `None`、`SetPoints`、`SetPoints2`。不要假设支持
STATIC/EVENT 模式、故障、执行轨迹、动态目标、日历触发或带确认动作。

## points.csv

表头至少为：

```csv
alias,kind,element,phase,command,delay_s
```

可选追加 `terminal`、`winding`。`alias` 最长 128 字节且必须唯一；`kind`、`element`、单位和写目标必须与
当前引擎文档一致。写目标的所有权、端口、相别和限幅由引擎最终校验。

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

定位错误时先检查 manifest/path/hash、points 表头、模型七列和事件/动作引用，再检查 TIME、fault 和
execution_trace 组合。引擎的 `aoe_strategy_*` 错误是权威语义诊断，不要用错误文本猜测所有权或目标。
