# V4 部署与发布

部署健康检查通过后，人工验收按 [V4 测试人员须知](v4-tester-guide.md) 执行。测试人员不负责运行部署脚本；发布负责人
应提供环境地址、前后端 Git hash、引擎资源 snapshot 和本轮是否复用历史数据库等基线信息。

## Empty database cutover

V4 不提供V3或不兼容开发schema的迁移兼容层。从这类数据库切换时，先停止服务，备份后同时移走SQLite文件和整个
`DATA_DIR`，再从空目录执行initial及后续全部迁移。已有兼容V4库由启动过程应用待执行增量迁移，无需因案例目录更新而清库；只删除其中一项会留下无法解释的 artifact 或元数据，禁止启动。确认新版本稳定前保留备份，
但不能把旧库或旧 artifact 混入 V4 目录。`backend/resources/init_users.csv` 必须为 `ID,NAME`；初始密码等于 ID。
种子 SHA-256 变化会让已有库启动失败，此时也必须再次同时重置数据库和 `DATA_DIR`。V5 新增 `00000000000005_aoe_strategy_bundle`、`00000000000006_source_kind_check`、
`00000000000007_result_datasets_cosim`、`00000000000008_comparison_dataset_pair`、`00000000000009_cosim_run_deletion`、
`00000000000010_cosim_audit_cleanup` 和 `00000000000011_cosim_legacy_datasets`。迁移 10 只清理已删除联仿结果的残留
审计 artifact 引用，使 GC 和重启可继续，不重复释放配额，不改动存活结果；迁移 11 为已经迁入 CAS 的旧成功结果
补齐普通数据集索引，不重复持有引用，down 不拆除已发布血缘。若开发库由不兼容 schema 构建，仍必须执行这套空库重置，不能只替换
二进制或只清空其中一侧。

## Required configuration

当前 Agent bundle 为 `v5.2.1`（`aoe-strategy@1.2.1`）；显式设置 `AGENT_BUNDLE_VERSION` 时须匹配。
本轮 AOE 文档/catalog 与包合同更新后必须重启以发布新的不可变 engine snapshot。旧 `.v1`/`.v2` 策略包需按
统一 `psa.aoe.strategy.bundle`、`schema_version=1` 重新发布新资源，不能原地改包或复用旧 hash。
应用仍不接受远程策略 URL/服务器根；不得因为引擎存在可选 remote feature 就扩大当前产品权限。

生产必须配置 `DATABASE_URL`、持久化 `DATA_DIR`、`TENSOREVAL_BIN`、`SPARROWZZ_DIR`，以及所选 LLM provider 的配置。
需要 HELICS 联合仿真时还必须显式配置 `PSA_HELICS_BIN`；未配置时 HELICS 功能不可用，tensoreval 行为不变。
监听地址由 `BIND_ADDR` 设置，默认 `127.0.0.1:8080`，DellServer 使用 `127.0.0.1:809`。
binary 必须支持命名 Parquet input、`--result-dir`、`--output-format parquet` 与两种模型 import profile；RSS
语法不由 zjudss 静态校验。资源目录必须包含受支持 schema 的 catalog、可安全读取的文档与案例。启动从当前目录动态计算资源
snapshot，不固定 eig-rs/sparrowzz commit、binary SHA、资源 hash 或案例数量。生产没有 stub 回退，也不会自动
checkout、pull、reset、clean、构建或改写配置的 eig-rs 工作树。

启动顺序固定为：先功能性探测 `TENSOREVAL_BIN`；若配置 `PSA_HELICS_BIN`，再探测 HELICS binary 并加载
`SPARROWZZ_DIR/dss/helics` 案例/catalog 与 `SPARROWZZ_DIR/dss/docs` 下的 HELICS 文档/catalog；随后从
`SPARROWZZ_DIR` load tensoreval 资源 snapshot，最后校验源 hash 并原子 publish。binary capability 与资源目录合同分别失败关闭；资源 load 不接收 binary feature 集合，也不会因 capability
结果裁剪 catalog、文档或案例。上述资源门禁之后才打开数据库、应用待执行迁移、恢复中断运行、校验/播种用户，
再登记snapshot并完成应用状态与上传/资源恢复，最后监听HTTP。任一步失败都不会开放服务端口。
当前启动读取provider/model配置，但不会发起真实LLM请求；凭据及provider客户端在请求Agent构造时校验。
`/health`不检查LLM可用性，仍需单独的真实模型旅程验收。

HELICS 预检先读取 `capabilities --json` 和 `cosim contract --json`，再执行已发布 one-MG
案例的 project、全部命名 Parquet validate 与真实 run，校验五类结果。能力与功能预检阶段各限
180 秒；业务仿真没有新增固定执行上限。结果合同来自同一二进制，包含列序、类型、单位、实际空值、
复合主键和最少行数；当前不支持支路电流及设备状态，不能将空表作为实现。

当前原生构建生成的文档已声明 QSTS、project/run/replay 可用；文档更新后需重启以发布新的不可变快照，
已有运行保留冻结身份。文档中的“至少选择一类结果”不放宽当前二进制的四类必需结果约束：
`bus_voltage`、`pcc_exchange`、`coupling_status`、`summary` 必须选择，`event` 可取消。

拥有当前源码的 HELICS release 二进制后，执行真实发行旅程：

```bash
PSA_HELICS_BIN=/path/to/psa-helics-federate SPARROWZZ_DIR=/path/to/sparrowzz \
  ./scripts/test-helics-release
```

该脚本依次运行 HELICS 进程边界、文档/资源快照、应用确认/组合/运行/结果发布和已发布案例
project/validate/run/replay；`--pcc-bindings` 是隐藏内部参数，二进制必须与当前 zjudss adapter 匹配。

`PSA_HELICS_BIN` 指向解压包的 `bin/psa-helics-federate`，保留其相邻 `lib/` 运行库，不能使用普通
`tensoreval` 代替。最新引擎的 named model input 已支持母线 ID 大小写等价，但 2026-12-03 的真实回归发现
应用使用的 `cosim compose` 路径尚未完成同样的身份物化。发行旅程包含大写模型母线 ID 的确认/组合/运行回归；
此项失败时不能用普通工作流或启动探测通过宣称该兼容性已交付。实际诊断见开发状态当日记录。

HELICS 报告目录独立限制为 10,000 条目、单文件 2 GiB、合计 8 GiB，机器清单另限 1 MiB；
运行中与退出后拒绝软链接和特殊文件。进程父任务结束时先终止遗留进程组，再等待日志管道关闭。
资源复制并原子发布到 `DATA_DIR/helics-resources/<snapshotId>/`：`manifest.json` 为身份，
`source/dss/helics` 是案例完整只读副本，`source/dss/docs` 只冻结 `helics-manifest.json` 声明的 HELICS
文档与 catalog 文件；后续读取全部指向该副本。复用必须核对文件集合、大小与哈希；来源树删除或变化不影响已发布副本。
`dss/docs/catalog/helics-engine.json` 的 capabilities/output_formats 是文档声明的子集，发行二进制仍必须通过
`capabilities --json` 的 qsts/native_helics/parquet 与角色预检；案例 catalog 的 required capabilities
还须全部存在于该二进制，否则启动失败关闭，不使用测试合成文档替代。

应用配置及默认值如下；`TENSOREVAL_BIN`、`SPARROWZZ_DIR`、LLM secret 没有生产回退值。

| 变量 | 默认值 |
|---|---:|
| `BIND_ADDR` | `127.0.0.1:8080` |
| `DATABASE_URL` | `sqlite://backend.db` |
| `DATA_DIR` | `data` |
| `LLM_PROVIDER` / `LLM_MODEL` | `deepseek` / `deepseek-v4-pro` |
| `AGENT_BUNDLE_VERSION` | `v5.2.1` |
| `SESSION_TTL_DAYS` / `SESSION_COOKIE_SECURE` | `30` / `false` |
| `AGENT_MAX_CONCURRENT_RUNS` / `AGENT_MAX_USER_RUNS` / `AGENT_QUEUE_CAPACITY` | `8` / `2` / `32` |
| `AGENT_MODEL_RETRY_MAX` | `2` |
| `SCRIPT_REPAIR_MAX_ATTEMPTS` / `SCRIPT_REPAIR_STDERR_MAX_BYTES` | `3` / `65536` |
| `ENGINE_PROCESS_OUTPUT_MAX_BYTES` | `1048576` |
| `UPLOAD_SINGLE_FILE_LIMIT_BYTES` / `UPLOAD_BATCH_LIMIT_BYTES` / `UPLOAD_STAGING_TTL_HOURS` | `52428800` / `524288000` / `24` |
| `ARCHIVE_MAX_ENTRIES` / `ARCHIVE_MAX_EXPANDED_BYTES` / `ARCHIVE_MAX_COMPRESSION_RATIO` | `1000` / `2147483648` / `100` |
| `USER_ARTIFACT_LIMIT` / `USER_STORAGE_LIMIT_BYTES` / `STORAGE_WARNING_RATIO` | `20000` / `21474836480` / `0.8` |
| `RESULT_MAX_FILES` / `RESULT_MAX_FILE_BYTES` / `RESULT_MAX_TOTAL_BYTES` | `100` / `2147483648` / `8589934592` |
| `PSA_HELICS_BIN` | 未配置（HELICS 不可用） |

`LLM_PROVIDER=deepseek` 使用 `DEEPSEEK_API_KEY`。`LLM_PROVIDER=bailian` 使用百炼的 OpenAI-compatible Chat
Completions，并要求显式配置 `LLM_MODEL`、`BAILIAN_API_KEY` 和 `BAILIAN_BASE_URL`；例如北京共享 endpoint 为
`https://dashscope.aliyuncs.com/compatible-mode/v1`。生产推荐使用
`https://<WorkspaceId>.cn-beijing.maas.aliyuncs.com/compatible-mode/v1` 形式的业务空间专属 endpoint。
百炼 API Key 与 endpoint 必须属于同一地域，服务不会跨地域猜测或回退。

`SPARROWZZ_DIR` 直接指向 `eig-rs/sparrowzz`；案例根固定为 `SPARROWZZ_DIR/dss/rssbundle`。候选资源必须让每个案例以直接包含
`manifest.json` 的 `.rssbundle` 目录发布；中间目录只用于分类。manifest 声明的入口和 files 必须是 bundle 内安全
相对路径，文件存在且 SHA-256 一致。单个无效案例会作为不可导入叶节点及脱敏诊断保留，目录逃逸或全局限制错误
仍使启动失败。

资源会原子发布到 `DATA_DIR/system/engine-resources/<snapshotId>`，运行进程内保持不变；更新 eig-rs 后必须重启。
限制为 512 篇 Markdown、单篇 4 MiB、文档总计 64 MiB、2,048 个案例、每案例 10,000 文件/2 GiB、依赖深度
64。超过限制返回 `engine_resource_limit_exceeded`；扫描和发布之间发生变化返回
`engine_resource_changed_during_scan`。启动后可直接替换 binary，后续 adapter 调用使用路径上的当前普通文件；
文件不存在或不再是普通文件时返回 `engine_binary_unavailable`。替换后的 binary 不会重新执行启动能力探测。

公网由 HTTPS 反向代理提供 TLS，转发 `/api` 和 SSE，并设置：

```dotenv
SESSION_COOKIE_SECURE=true
```

Cookie 固定 HttpOnly、SameSite=Lax、Path=/。当前相同 ID/密码约定仅用于已批准的试用环境，不应宣称安全。

旧环境变量 `OWNER_ARTIFACT_LIMIT`、`OWNER_STORAGE_LIMIT_BYTES`、`AGENT_MAX_OWNER_RUNS` 会被启动配置明确拒绝。
V4 只接受 `USER_ARTIFACT_LIMIT`、`USER_STORAGE_LIMIT_BYTES`、`AGENT_MAX_USER_RUNS`。其他默认值和完整模板以
`backend/.env.example` 为准；生产至少显式设置 `DATABASE_URL`、`DATA_DIR`、`TENSOREVAL_BIN`、
`SPARROWZZ_DIR`、`SESSION_COOKIE_SECURE=true` 和所选 provider 的上述 LLM 配置。

## Build and start

```bash
cd backend
cargo run --release
```

```bash
cd frontend
npm ci
npm run build
# 由静态服务托管 dist，并把 /api 代理到后端
```

默认限制：Agent 实例/用户/session 为 8/2/1，等待 32，引擎进程 4；单文件/批次 50/500 MiB；每用户
20,000 artifacts / 20 GiB，80% 告警；数据页最大 500。

## DellServer 部署

访问地址 https://sgool.zju.edu.cn/zjudss/，文件仅放在 /home/sgoolweb 下，systemd unit 除外：

- /home/sgoolweb/zjudss/：zjudss、tensoreval、sparrowzz/ 和运行配置 .env；启动后生成 app.db 与 data/。
- /home/sgoolweb/zjudss/www/：前端 index.html 和 assets/。
- /etc/systemd/system/zjudss.service：安装仓库 deploy/zjudss.service，使用 sgoolweb 账号运行。

后端目录需要 sgoolweb 可读写，.env 权限为 0600，由 systemd 加载；引擎路径必须指向上述实际文件。
不保留 bin/、engine/、current、releases、构建信息、校验摘要、更新配置或更新脚本。
Nginx 由管理员维护：静态根为 /home/sgoolweb/zjudss/www/，/zjudss/api/ 转发到 http://127.0.0.1:809/api/，
SSE 关闭缓冲。前端构建使用 VITE_BASE_PATH=/zjudss/、VITE_API_BASE_PATH=/zjudss/api。

安装 unit 后执行 systemctl daemon-reload 与 systemctl enable --now zjudss.service。
809 属于低位端口，unit 通过 CAP_NET_BIND_SERVICE 允许 sgoolweb 绑定；.env 中的同名设置会覆盖 unit 的 Environment。
启动会通过 adapter 验证 tensoreval 的 Parquet 与两种导入能力；不兼容时应更新引擎。

后续在当前 Linux x86_64 开发机运行 `./scripts/deploy`，默认连接 SSH 别名 DellServer；
也可用 `./scripts/deploy 用户@主机` 指定目标。脚本本地执行 Cargo release、npm ci 和前端构建，
同时下载 tensoreval 与 sparrowzz 资源，经 SSH 上传 zjudss、www/、tensoreval 与 sparrowzz/，沿用远端
.env、数据库和 data/。WebDAV 凭据读取本机 `deploy/update.conf` 中的 `WEBDAV_USER`、
`WEBDAV_PASSWORD`，也可通过环境变量提供；配置使用 Bash 赋值语法，特殊字符密码用单引号包裹，
不写入运行 `.env`，也不上传目标机。下载失败不操作远端；上传完成后通过 SSH 终端执行 sudo 停服、替换和启动；
健康检查失败恢复旧程序、前端、引擎和资源，持久化数据不回退。
临时上传目录会在正常完成或成功回退后清理。无需在目标机保存更新脚本、配置或构建工具。
编译前准备真实 backend/resources/init_users.csv；本机与目标机需兼容 CPU、glibc 和 SQLite 运行库。
可通过 DEPLOY_DIR、SERVICE、HEALTH_URL、HEALTH_TIMEOUT、VITE_BASE_PATH 和 VITE_API_BASE_PATH 覆盖默认值。
下载地址可通过 `TENSOREVAL_URL`（完整二进制 URL）和 `SPARROWZZ_URL`（资源树 tar.gz）覆盖。
普通 CI 继续使用测试 CSV；真实依赖发布门禁使用 INIT_USERS_CSV Secret。

## Deterministic gate

V4 Task 3 起，候选发布还必须通过 `process_engine_v4`：stdout/stderr 有界流式捕获、运行中结果目录监控、future 取消时
进程组终止和退出后单次严格 final scan 均属于 adapter 发布门禁；monitor 与 final scan 共用结果目录扫描实现，
final scan 仍在进程退出后独立执行。RSS 脚本不再依赖 zjudss 静态语法校验能力。

所有生产 `tensoreval` 调用均无墙钟执行上限；遗留环境变量 `TENSOREVAL_TIMEOUT_MS` 会被忽略。调度器并发/队列上限、
stdout/stderr 保留上限和结果文件数量/大小/路径安全限制仍生效。普通仿真和受管工作流可由用户取消；导入、案例投影和
派生分析没有用户取消入口，只会因完成、实际错误、结果安全拒绝或服务停止而结束。自动化测试可以保留独立看门狗，
但该看门狗不是生产引擎截止时间。

```bash
cd backend
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --features e2e-test
cd ../frontend
npm ci
npm test -- --run
npm run build
npm run test:e2e
cd ..
./scripts/check-functional-coverage --require-pr
git diff --check
```

前端行为测试验证案例导入完整确认卡只出现在模型工作区、对话只保留可定位摘要、普通上传完整卡只出现在数据文件页。

## Published case facade coverage

2026-10-30 起以 `dss/docs/catalog/case_projections.json` schema v2，以及 rssbundle manifest schema v2 单研究和
schema v3 有序多阶段研究为唯一合同，不保留 schema v1 兼容。目录中的 profile、manifest 和引用数量都由本次资源 snapshot 动态发现；正式接收
不固定 profile 或案例数量，只要求目录计数自洽、所有 manifest 引用启用 profile 且本次真实 projector 零失败。

2026-12-09当前上游清单已增至208个bundle，新增CIM IEEE13及北美低压网Master／SecPar。
三例沿用 `dss_execution`，同时冻结Newton算法与精确线路模型。
同日新增单PV Watt-Var显式Snapshot，沿用 `dss_static_newton_v1`／`ds_newton_raphson_pf` 与 `exact`。必须配套包含初始开关排序和
LineCode快照及单PV WATTVAR／VARMAX Snapshot修复的新 `tensoreval`；仅复制新案例并继续使用旧binary不足以证明可执行。
同日新增Civanlar的 `project_dss_snapshot_execution_plan`／`dss_snapshot_execution`，
需要包含显式调用方Snapshot导入与普通线路控制修复的新binary；复用既有40表门面。
新增ExpControl完整五段要求包含Clear声明作用域和单相动态Static状态修复的binary；
复用既有 `dss_execution`，不能只复制bundle而继续使用旧引擎。
重启后由loader从显式 `SPARROWZZ_DIR` 只读加载并发布新snapshot，运行中的旧snapshot不热更新，
既有运行和配置保留冻结身份；无需为新增案例清空数据库或修改历史artifact。
2026-12-10本项目已完成当前208入口真实ProcessEngine投影及8种profile代表运行，报告与实际snapshot／binary
身份见[开发状态](development-status.md#2026-12-10-新案例消费端同步与真实投影验收)。后续候选仍须按其实际资源和binary重新验收。完整范围与未支持入口见[引擎配置对照](engine-solver-configuration.md#官方案例资源与导入边界)。

2026-10-30 当次已接受的候选证据中有 9 个投影 profile（7 个启用、2 个以稳定诊断禁用）和 144 个
manifest 案例，可导入覆盖为 **144/144**。案例实际引用 6 个 profile；启用但当时没有案例的
`dss_static_radial_v1` 仍可供后续 bundle 使用。`AutoAdd` 和 `RelCalc` profile 保持禁用，不会被伪装成可执行门面。
该次候选发布门禁对 144 个案例逐一调用当时的真实 binary，证据为 **144/144 投影成功、0 失败**，而不是仅根据
manifest/profile 静态匹配推断可导入。下表也是该次证据分布，不是未来 snapshot 的固定门槛。

| manifest 来源函数 | 目标 DataFrame 门面 | 案例数 |
|---|---|---:|
| `ds_newton_raphson_pf` | `ds_newton_raphson_pf` | 1 |
| `ds_radial_dss_plan` | `ds_radial_execution_plan` | 121 |
| `ds_newton_raphson_dss_plan` | `ds_newton_raphson_execution_plan` | 10 |
| `ds_dss_fault_study` | `ds_fault_study` | 3 |
| `ds_dss_harmonic_plan` | `ds_harmonic_execution_plan` | 3 |
| `ds_dss_dynamic_plan` | `ds_network_dynamics` | 6 |

2026-11-06 当前候选使用 binary SHA-256
`c7dce676f954d090780a6f9ff7b4f81382e4d16e047d8292169c74cb0742a369` 和资源 snapshot
`ers_7d30a9cba13a8bf2ba4741e4fa2010df` 重新生成证据：150/150 manifest 可导入、150/150
真实 projector 成功、0 失败，6 个被引用 profile 的代表 `managed.rss` 全部成功。当前分布为静态 Newton 1、
径向执行计划 123、Newton 执行计划 13、故障研究 3、谐波 3、网络动态 7；目录仍有 9 个 profile，
其中 7 个启用、2 个以稳定诊断禁用。该数量仍是本次 snapshot 的证据，不是固定接收门槛。

manifest 的 `study.results` 是原生 bundle 结果全集，`projection.results` 是受管门面实际选择的有序子集。
后端要求子集中的每个 source 按原生顺序出现，并精确匹配 profile 的 `bundleResultMap`、target 和
`result_<source>` binding；未知、重复、重排或错误映射仍失败关闭。Dynamic V13 GFL 案例因此以 16 个原生结果和
15 个受管结果通过，代表运行也实际返回 15 个 dataset。

schema v3 的 `study_sequence` 额外发布零基连续 stages、阶段状态和 compatibility aggregates；projection source
可以引用 `stageIndex.result`、`study_status` 或只合并同一目标结果的兼容 aggregate，binding 可以保留资源发布时的
稳定别名。其 Data 型 `sequence_request` 已由 projector 生成，release 代表运行不再按 Struct selector 重写该输入；
门面的 `ordered_stage_selection` 仍对用户选择的最少结果数量和阶段字段执行服务端约束。

启动时后端同时校验 projection profile 与目标 facade 的输入、结果、schema kind、顺序及映射；每个 manifest
还必须逐字段匹配 profile 的 source/projector/target/managed entry/结果映射。案例应用时，后端在私有 staging 树内
以 `.rssbundle` 结尾的 acquisition root 保留完整案例树，再调用 profile 指定的 projector；这保证 DSS redirect 仍按
bundle 根解析。后端严格接收 `projectorOutputs` 声明的全部有序 Snappy Parquet：`model` 成为模型表候选，
`data`/`struct` 成为普通本地资源候选，diagnostic 输出只进入批次诊断。浏览器、LLM 和 `managed.rss` 都不会获得
DSS 路径或 projector 调用；用户确认发布后，门面脚本只使用稳定 alias 对应的 DataFrame。

普通用户上传的 DSS 仍使用静态/单次 Solve 分类器；只有来自不可变 engine snapshot 的 Case 批次使用
`project_case`。更新 eig-rs 后必须重启服务以发布新 snapshot。`Run_Scan` 等谐波案例由 harmonic profile 提供
频率轴、频谱、监视器、计划和快照等独立 Data/Struct 输入，不再退回路径型函数。

## Candidate real-dependency gate

受保护环境提供仓库级 `INIT_USERS_CSV`，并以环境变量 `LLM_PROVIDER`（缺省 `deepseek`）选择真实模型。
DeepSeek 需要 `DEEPSEEK_API_KEY`；百炼需要 `LLM_MODEL`、`BAILIAN_API_KEY` 与 `BAILIAN_BASE_URL`。
workflow 每次检出 eig-rs 默认分支（含 submodule），构建当前
`tensoreval`，设置 `TENSOREVAL_BIN/SPARROWZZ_DIR` 并运行：

```bash
cargo build --manifest-path target/eig-rs/Cargo.toml --release -p mems --bin tensoreval \
  --no-default-features --features tensoreval-cli,with_dsa_mumps,aoe-strategy
./scripts/test-release-engine
./scripts/test-release-integration
./scripts/check-functional-coverage --require-release
```

`tensoreval-cli` 提供发布门禁使用的命令行入口，`with_dsa_mumps` 提供 DSA MUMPS 求解后端，`aoe-strategy`
提供 RSDss 第 34 个 `strategy` 输入与 AOE 自定义策略执行；V5 候选发布不得省略 `aoe-strategy`，也不得用 eig-rs
默认 features 代替这组显式合同。未启用该 feature 时 AOE 运行返回引擎 `aoe_strategy_feature_disabled`
诊断，且不能标记 V5 AOE 门禁通过。Cargo 参数的正式拼写是 `--no-default-features`。

真实旅程从固定用户登录开始，上传 21 个静态导入 DataFrame 并确认拆分为 20 张模型表和一个 `para` 普通资源，
通过明确自然语言让 Agent 发布精确草稿并自动激活，让对话 Agent 通过动态目录建立研究配置，用户确认后由 ScriptAuthor 生成、执行并在需要时修正脚本；
成功后再次点击脚本“运行”，让真实对话 Agent 读取 active `bus` 和 list 型 `bus_voltage`，按当前引擎文档使用
`assert_all` 与严格锁步 `explode` 生成 `time,bus,phase,v_pu` 的逐相标幺结果；门禁逐页读取全部派生行，校验完整行数、有限值、
精确 active-model/dataset 血缘和冻结脚本。随后用带稳定键和标量数值列的
`load_state` 验证运行比较，再删除一个来源结果并验证运行及物化派生仍可读取。引擎门禁
另外真实执行两种 import profile、命名 input、多个 Snappy Parquet 输出和失败诊断。报告保存测试 ID、Agent
bundle hash、`result-analysis@1.3.0` 版本/hash、用户 seed hash/数量、engine contract/checks 和 binary hash，不保存用户 ID、密码、Cookie、secret
或物理路径；同时记录动态 `engineResourceSnapshot`、rssbundle 发现/manifest 有效/受管研究可导入/不可导入数量、
发现的 study 类型、案例函数到门面的覆盖及代表运行。报告中的 `projectedExamples` 必须等于可导入和发现的 bundle 数，
`projectionFailures` 必须为零，`caseProjections` 必须为每个稳定案例 ID 保存唯一的 Model/Data/Struct/diagnostic 数量摘要；
原始 stderr、脚本和物理路径不进入报告。binary hash 和 snapshot 是本次证据，不是接收门槛。
Agent bundle 报告版本与工具轨迹权限都必须读取本次 `backend/resources/agent/v5/manifest.json`；release shell、真实旅程和
手工全案例旅程不得维护版本字符串或完整工具 allowlist 的镜像。
真实门禁要求至少一个 rssbundle，且每个 manifest 案例都必须声明启用的 V4 门面和可执行的 Model/Data/Struct
投影；`nonImportableExamples` 必须为零。动态门面必须 `enabled_count == catalog_entry_count` 且零诊断。
投影目录允许保留没有案例引用的显式 disabled profile，但必须满足
`enabled_count + disabled_diagnostic_count == catalog_entry_count`，且任何 manifest 都不能引用 disabled profile。
门禁先对本次 snapshot 的每个可导入案例运行一次真实 projector 并验证全部目录声明输出。
随后对每个被案例引用的 profile，从投影成功的案例中选择一个代表，以其 DataFrame 输出作为命名输入执行
`managed.rss`；代表数量等于本次被引用 profile 数。执行前按 profile 的 `resultSelector` 合同，将 manifest `projection.results` 经 `resultMap` 映射后的 target
集合写入指定 Struct 字段；因此真实门禁同时覆盖每个当前 study family、案例结果选择和实际输出数量，而不写死
门面数、profile 数或案例数。

2026-11-15 当前 binary SHA-256 为
`5e9cadcee2f805fa159645749a79c1b024e8ce65640a0e59ca8b633514204c03`，snapshot 为
`ers_e55e78361140561635c393a41c4f5010`。真实百炼旅程已通过：逐相分析产生 12 行、标量 `phase`、
完整脚本与精确两源 lineage，后续比较和 tombstone 恢复也通过。但全案例引擎门禁为
193 可导入、171 成功投影、22 失败，故本 snapshot 仍不是可发布候选；不得删除失败案例或放宽零失败断言。

## Opt-in all-case semantic journey

候选发布门禁的全案例 projector 通过只证明该次 snapshot 的 projector 与目录合同可用，不证明后续对话发布、提示词、
研究配置、脚本和结果链路。上文 144/144 和 150/150 都是有日期、有 binary/snapshot 身份的候选证据，不能代替
下一次 snapshot 的报告。
需要该证据时，由已知会把案例/工作区上下文发送给所选真实 LLM provider 的测试人员显式运行：

```bash
./scripts/test-manual-case-journeys
# 聚焦或失败续跑：
CASE_JOURNEY_EXAMPLE_ID=ex_... ./scripts/test-manual-case-journeys
CASE_JOURNEY_FACADE=ds_fault_study ./scripts/test-manual-case-journeys
CASE_JOURNEY_RESUME_REPORT=target/manual-case-journeys/report.json ./scripts/test-manual-case-journeys
```

入口校验所选 provider、`TENSOREVAL_BIN` 和 `SPARROWZZ_DIR`；Playwright 配置也要求包装脚本生成的显式 opt-in 标记，不能
直接绕过入口。入口建立隔离 SQLite/`DATA_DIR`，使用单 worker，并把逐案例
checkpoint 和按门面汇总写入 `target/manual-case-journeys/report.json`。报告只保留 stable ID、bundle/snapshot/prompt hash、
阶段耗时和稳定错误码，不保存 Cookie、secret、物理路径、原始 stderr 或脚本正文；trace/screenshot 写入一次性运行目录并随之清理。
续跑会拒绝不同 snapshot、bundle 或案例集合，并在原地续跑前备份输入报告。该命令不会被普通 E2E、PR 或候选发布脚本
调用。只有默认选择下本次发现的全部可导入案例均通过，才能声明全案例语义链路通过；聚焦/续跑仅用于人工诊断和复验。

结果验收按逻辑 Arrow 类型族处理字符串和 list/matrix，非空合同通过实际值扫描证明；缺失 unit 元数据允许通过，但
存在且冲突的 unit 必须拒绝。该规则用于适配真实 tensoreval 的 `Utf8View`、`LargeList` 和物理 nullable 表示，不会
放宽列名、顺序、元素类型或实际 null。

服务重启会恢复未完成上传和受管 workflow；可安全继续的工作进入队列，无法继续的执行收敛为稳定终态。每次启动只读取
当前 `SPARROWZZ_DIR` 并发布新的不可变 snapshot；运行中的历史继续引用旧 snapshot。资源树变化后必须重启，单独替换
`TENSOREVAL_BIN` 则由下一次 adapter 调用直接读取当前普通文件。

## Failure handling

`engine_contract_mismatch` 表示当前 binary/catalog 不满足应用协议；`engine_resource_hash_mismatch` 表示 bundle
自校验或已发布 snapshot 损坏。应修复当前 eig-rs/配置或正式更新应用协议与测试，不得放宽校验或退回
CSV/stub。运行中断会在重启后收敛失败；已发布模型、脚本、结果和分析不回滚。

## 2026-12-10 DOC 1_1资源增量

上游209个bundle包含新增 `Examples/DOCTechNote/1_1.rssbundle`。不能只复制bundle并沿用旧binary；
须按本章既有流程使用匹配tensoreval重启并生成新资源snapshot，再验收新增案例。
原有208/208投影及profile代表运行记录不自动覆盖新案例。本轮未部署、重启服务或变更既有不可变资产。

## 2026-12-10 DOC 1_2资源同步范围

上游210个bundle新增 `Examples/DOCTechNote/1_2.rssbundle`，复用1_1所需引擎能力与Newton／exact。
按本章流程重启匹配binary并生成新资源snapshot，再独立验收新增案例；本轮只改文档，没有部署或重启。
2_1在活动端子与保护后开断计量区域合同处停止，未作为可运行案例发布。


2026-12-10后续修复验收已用当前匹配binary完成210/210案例ProcessEngine投影和8类profile代表运行；报告身份与发布门禁剩余边界见[最新状态](development-status.md#2026-12-10-明确代码缺陷修复与最终回归)。此前208/209/210增量段落保留当时尚未验收的记录；本次仍未重启生产服务或执行真实LLM长测。

## 2026-12-10 DOC 2_1资源增量部署边界

上游211个bundle包含新增 `Examples/DOCTechNote/2_1.rssbundle`。部署时需匹配本轮端子、保护重算、
计量区域与端口电压修复的binary，重启并生成新资源snapshot后再验收新增案例。既有运行保留冻结身份。
本轮仅同步文档，没有部署、重启或变更服务端不可变资产；208/208旧验证不自动覆盖新增案例。

## 2026-12-10 DOC 2_2资源部署边界

新增 `Examples/DOCTechNote/2_2.rssbundle` 后上游共212个bundle。部署须匹配本轮故障母线绑定与保护重算的binary，
重启生成新资源snapshot，再独立验收新增案例；既有运行保留冻结身份。
本轮仅同步文档，没有部署、重启或变更服务端不可变资产；208/208旧验证不自动覆盖新增入口。


## 2026-12-11 214案例部署前提与验证范围

消费端已完成当前214/214真实ProcessEngine投影及8类profile代表运行，见[实际snapshot与binary](development-status.md#2026-12-11-214案例消费端同步验收)。新增DOC 2_1／2_2、RunVplot和基础SeasonTarget不需要新环境变量、数据库迁移或清库；部署时配置具备相应能力的当前binary，重启后只读发布新snapshot，既有配置和结果保留冻结身份。
214案例同步首轮遇到的AOE字段差异已由[格式修复](development-status.md#2026-12-11-aoe-control_models格式修复)关闭，当前完整引擎门禁通过。该结果仍不代表真实LLM、HELICS或正式部署已验收。本轮未部署、重启或修改 `.env`，真实LLM和HELICS发行仍独立验收。


## AOE control_models格式修复后的升级

当前Agent bundle为 `v5.2.1`，`aoe-strategy@1.2.1`，默认配置与 `.env.example` 已同步；若部署显式设置 `AGENT_BUNDLE_VERSION=v5.2.0`，升级前须改为 `v5.2.1`，否则启动按版本不匹配失败关闭。本轮不改本机 `.env`，也不重启生产服务。

上传manifest要求非空有序 `control_models`；旧 `models` 字段及混用拒绝。旧包应按当前合同发布新资源；历史artifact/hash和冻结输入不原地改写，旧格式下载仍保持原字节，旧格式模型读取与执行不自动迁移。Agent生成包的模型目录使用 `aoes/`，工具参数及资源摘要的 `models` 不改名，不能将其误当成manifest旧字段。部署无需数据库迁移或清库；当前真实引擎门禁与待独立验证范围见[开发状态](development-status.md#2026-12-11-aoe-control_models格式修复)。
