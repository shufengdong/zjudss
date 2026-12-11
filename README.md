# ZJU DSS

配电网仿真智能体 V4。用户可以上传单个 `.rss`、ZIP/目录形式的 `.rssbundle`，也可以分批上传
CSV、Excel 或 Parquet DataFrame。模型表进入可变草稿和不可变版本；负荷曲线、预测数据、`para` 等
Data/Struct DataFrame 作为独立数据资源管理。自然语言 Agent 先给出研究方法、输入参数和预期结果的详细说明，再准备研究配置；用户在可收起的参数卡、资源卡和结果卡中
确认全部细节后，后台生成脚本、立即执行，并在失败时按预算自动修正。聊天、资源、模型版本、受管工作流、运行、
结果数据集和分析血缘都持久化，可在刷新后恢复。

后端使用 Rust、Axum、rig、Diesel/SQLite，通过受控工具调用 `tensoreval`；前端使用 React、
TypeScript、Vite 和 ECharts。仿真及派生分析结果统一保存为 Snappy Parquet，数据库只保存元数据、
血缘和 artifact 引用。

后端目录仍为 `backend/`，其中 Cargo package 与 library crate 均命名为 `zjudss`；Rust 二进制、
集成测试及外部调用统一通过 `zjudss::` 引用库接口。

## 已实现能力

- 单 RSS、rssbundle、CSV、Excel、Parquet 和分批追加上传；DataFrame 类型按列名推断。
- active/draft 模型工作区、不可变版本、错误文件重传、替换、移除、激活和回退。
- 内置案例搜索与导入；确认切换时原子发布并激活模型及配套资源，随后可用自然语言修改和研究。
- 36 个 Agent 工具、6 个按需领域技能、明确自然语言发布当前精确草稿、可按当前配置 revision 修改结果、动态研究门面目录和独立无工具 ScriptAuthor。
- 统一上传用途确认；静态 DSS 的 21 个输出拆为 20 张模型表和普通 `para` 数据资源。
- 模型生成的研究说明、可按配置记忆收起状态的研究配置卡、Struct 参数卡、Data 列映射、结果选择、确认后自动执行和最多 3 次脚本修正。
- 原生 Parquet 仿真结果、自然语言结果分析、分页表格、六类用户配置图表和任务比较；后端返回稳定 `ChartModel`，不是任意 ECharts JSON。
- 固定用户登录、侧栏用户菜单、会话历史、全文搜索、可恢复 SSE、身份隔离、存储配额和并发调度。
- AOE 策略包管理与 QSTS 绑定；可选 HELICS 多网络研究、运行和统一结果工作台。
- 功能目录驱动的 Rust、Vitest、Playwright 和真实 LLM provider/tensoreval 发布验收；通过状态以当次报告为准。

引擎与机器目录现已提供 Normal、辐射状、Newton 三种算法的通用 `ds_pf` / `ds_qsts` 入口；本轮已同步目录 fixture、四值算法参数卡、DSS solver 三值、固定门面参数隐藏与通用 QSTS 消费链路。产品的研究发现与参数卡仍以启动时加载的 snapshot 为准，运行服务需用匹配 binary 和资源树重启后生效。入口、默认值、参数优先级与部署验收边界见[引擎算法与产品配置对照](docs/engine-solver-configuration.md)。

2026-12-09 上游资源树新增 CIM IEEE13 和北美低压网 Master／SecPar，官方 bundle 共208个。同日新增单 PV Watt-Var 的显式 Snapshot，沿用静态 Newton 投影；单成员 VARAVAL 和新 QSTS 仍拒绝。同日新增Civanlar原始模型的显式调用方Snapshot，使用专用导入投影并复用40表执行门面。
上述新增案例的原生数值与搬移门禁已在 eig-rs 通过；zjudss 的可见案例仍取决于已加载 snapshot，
须使用包含本轮导入修复的匹配引擎重启并验收，不能只更新资源树就宣称服务已接入。
当前案例范围及验收边界见[引擎配置对照](docs/engine-solver-configuration.md#官方案例资源与导入边界)。

## 目录结构

```text
zjudss/
├── backend/
│   ├── migrations/        # V4 initial schema 与后续增量迁移
│   ├── resources/agent/   # 内置 prompt、skill 索引和资源合同
│   └── src/
│       ├── api/           # REST/SSE handler 与 DTO
│       ├── application/   # 会话、调度、工作区、分析等业务编排
│       ├── agent/         # 可选 LLM provider、Agent 与按需知识加载
│       ├── tools/         # manifest 声明的受控 Agent 工具
│       ├── adapters/      # tensoreval / 可选 HELICS 的进程边界
│       ├── engine_resources/ # 文档、目录、案例的校验与不可变快照
│       └── db/            # SQLite repository
├── frontend/              # React 工作台、历史、上传、表格和图表
├── integration-tests/     # 功能目录、Playwright 和发布语义断言
├── scripts/               # 覆盖率与真实依赖发布门禁
├── docs/                  # 当前设计、部署、测试和状态文档
└── AGENTS.md              # 仓库开发约束
```

## 首次安装与启动

### 前置条件

- Rust 工具链（`cargo`）与 Node.js（`npm`）。
- 相邻仓库 `eig-rs`：已构建的 `tensoreval` 可执行文件，以及只读资源树 `eig-rs/sparrowzz`。
  `tensoreval` 的构建方式以 eig-rs 自身约束为准；必须关闭默认 features 并显式启用发布所需能力。例如在 eig-rs 目录执行：

  ```bash
  cargo build -p mems --release --no-default-features \
    --features tensoreval-cli,with_tsa,with_dsa,with_dsa_mumps,aoe-strategy --bin tensoreval
  ```

  得到 `target/release/tensoreval`。Native 稀疏后端是二进制能力，与研究参数 `algorithm` / `solver` 分开配置。

### 后端

后端生产路径不会回退到 stub，必须显式配置上述资源。首次启动从空库依次应用 initial 和后续增量迁移，并按
编译期嵌入的 `backend/resources/init_users.csv` 播种固定用户（初始密码 = ID），无需单独初始化数据库：

构建前需将项目外的真实用户 CSV 复制到上述编译输入位置；`integration-tests/fixtures/init_users.csv` 仅用于测试。

```bash
cd backend
cp .env.example .env
# 必填：TENSOREVAL_BIN、SPARROWZZ_DIR，以及所选 provider 的 LLM 配置
# DeepSeek：LLM_PROVIDER=deepseek、DEEPSEEK_API_KEY
# 百炼：LLM_PROVIDER=bailian、LLM_MODEL、BAILIAN_API_KEY、BAILIAN_BASE_URL
# 可选：AGENT_BUNDLE_VERSION（缺省 v5.2.1）、DATABASE_URL、DATA_DIR 等
cargo run --release
```

`SPARROWZZ_DIR` 直接指向经过校验的 `eig-rs/sparrowzz` 资源根，其中必须包含 `dss` 下合同固定的文档、
catalog、案例及其依赖。从仓库根看相邻开发树通常是 `../eig-rs/sparrowzz`；从 `backend/` 启动时对应
`../../eig-rs/sparrowzz`。当前相邻仓库不会被自动选中，必须显式配置。

启动依次完成引擎功能探测、可选 HELICS 预检、Agent 包校验和资源快照发布，再迁移数据库、恢复中断任务并播种用户。
日志中的 `[config] agent bundle = …, engine resources = …` 标识实际资源；随后输出 `[auth] users = …, seed = …`、
`[db] ready at …`，最后才是 `[http] listening on …`。`/health` 只证明进程可响应，不验证真实 LLM 请求。

### 前端

```bash
cd frontend
npm ci
npm run dev       # http://localhost:5173，/api 代理到 127.0.0.1:8080
```

生产部署改为 `npm run build`，由静态服务托管 `dist` 并把 `/api` 与 SSE 代理到后端。

固定用户初始密码与 ID 相同，只适用于当前明确接受风险的试用环境。公网 HTTPS 必须设置
`SESSION_COOKIE_SECURE=true`。完整变量、空库重置、artifact 布局和发布门禁见
[V4 部署与发布验收](docs/v4-deployment.md)。

在当前开发机执行 `./scripts/deploy`，本地编译并下载 tensoreval 与 Sparrowzz 后通过 SSH 一并更新 DellServer；也可传入其他 SSH 主机。

## 验证

```bash
cd backend
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --features e2e-test

cd ../frontend
npm test -- --run
npm run build
npm run test:e2e

cd ..
./scripts/check-functional-coverage --require-pr
git diff --check
```

全部案例的真实 LLM/引擎语义长测只在测试人员明确选择时运行，不属于上述自动回归：

```bash
./scripts/test-manual-case-journeys
# 可选：CASE_JOURNEY_EXAMPLE_ID、CASE_JOURNEY_FACADE、CASE_JOURNEY_RESUME_REPORT
```

逐案例脱敏报告写入 `target/manual-case-journeys/report.json`；失败后由人审阅手册提示词并筛选重跑，不自动让 LLM 改写。
当前214案例的真实投影与8种profile代表运行通过；案例按启动snapshot动态发现，无需固定修改数量。
完整引擎门禁已在AOE字段修复后通过；HELICS既有外部阻塞与真实LLM长测独立验收，见[当前验证记录](docs/development-status.md#2026-12-11-aoe-control_models格式修复)。

普通 PR 使用 Scripted LLM 和 ScenarioEngine 走生产前后端代码路径；候选发布另以 `LLM_PROVIDER` 选择的真实模型和运行时构建的
eig-rs 当前默认分支验证外部依赖。测试分层、覆盖率定义和当前数量见
[自动化集成测试设计](docs/integration-testing-design.md)。

## 文档入口

- [开发状态与关键决策](docs/development-status.md)：当前实现、硬边界和已验证结果。
- [系统架构](docs/architecture.md)：分层、身份、调度、存储和引擎资源机制。
- [HTTP/SSE 契约](docs/api-design.md)：前后端公共接口的权威说明。
- [数据库设计](docs/db-design.md)：V4 空库 schema、固定用户、不可变记录和血缘。
- [前端设计](docs/frontend-design.md)：自然语言交互、状态恢复和可视化。
- [模型工作区设计](docs/model-workspace-design.md)：摄取、版本、分析、比较和历史。
- [Agent Prompt 与领域技能](docs/agent-prompt-skills-design.md)：知识快照、技能门控和资源版本。
- [引擎算法与产品配置对照](docs/engine-solver-configuration.md)：通用/固定入口、DSS 路由、机器目录同步状态与部署验收。
- [部署与发布验收](docs/v4-deployment.md)：空库切换、必需配置、固定用户 seed、动态引擎资源和发布门禁。
- [自动化集成测试设计](docs/integration-testing-design.md)：功能目录和各测试层职责。
- [V4 测试人员须知](docs/v4-tester-guide.md)：已部署环境的人工冒烟、完整业务验收、案例提示词和错误归类。

`docs/superpowers/plans/` 保存已经执行的历史实施计划，不作为当前运行契约；发生差异时以上述当前文档
和代码为准。

同日新增原样 `Examples/ExpControl/Master.dss`：五段Daily／Static共432000步，复用 `dss_execution`／40表执行门面，冻结Newton／exact。完整原生轨迹及搬移验证已由引擎完成；消费端仍须使用匹配binary重启并验收新snapshot。

## 2026-12-10 上游DOC 1_1案例增量

Sparrowzz新增原始 `Examples/DOCTechNote/1_1.dss`，上游现为209个bundle、63个待支持独立入口和576个片段。
保留68个Relay、77个EnergyMeter及故障，复用 `dss_execution`／40表执行门面，冻结Newton／exact。
两阶段完整原生门禁及原位／改名搬移已通过，最终1170节点实际Parquet最大归一化复电压误差约1.12e-6。
详见[引擎发布证据](../eig-rs/sparrowzz/dss/rssbundle/doc_1_1_publication_evidence.md)。
本项目已有208/208真实ProcessEngine投影记录保持原口径；新增1_1尚需匹配binary重启、发布新snapshot并单独验收，
不把上游209案例证据改写成消费端209/209已通过。

## 2026-12-10 上游DOC 1_2与自动接入边界

上游Sparrowzz原样新增 `Examples/DOCTechNote/1_2.rssbundle`，当前210个bundle、62个未支持独立入口、576个片段。
复用既有模型和 `dss_execution`／40表，冻结Newton／exact；Normal／Newton完整原生门禁通过，
原位／改名搬移Parquet一致，最终1170节点最大归一化复电压误差4.42e-6。
下一项2_1需要扩展省略Open端子的活动上下文和保护后开断计量区域，按用户指定边界暂停新增案例，2_2未提升。
见[发布证据](../eig-rs/sparrowzz/dss/rssbundle/doc_1_2_publication_evidence.md)。消费端既有208/208验证口径保留；
本轮未重启服务、发布消费端snapshot或执行新增案例的ProcessEngine／LLM验收。

2026-12-10后续消费端验证已补齐当前210/210案例投影（含DOC 1_1/1_2）与8类profile代表运行；前述增量段落保留当时记录。真实LLM长测与生产重启未执行，详见[最新验证](docs/development-status.md#2026-12-10-明确代码缺陷修复与最终回归)。

## 2026-12-10 上游DOC 2_1接入

上游Sparrowzz已原样新增 `Examples/DOCTechNote/2_1.rssbundle`，当前211个bundle、61个未支持独立入口、576个片段。
保留缺省Open、68保护器和77计量器；复用既有模型与40表执行门面，冻结Newton／exact。
Normal／Newton完整原生门禁、9个实际DOC动作和改名搬移已通过，最终1170节点最大归一化复电压误差1.35e-5。
见[发布证据](../eig-rs/sparrowzz/dss/rssbundle/doc_2_1_publication_evidence.md)。需匹配本轮修复的binary并重启产生新snapshot；
本轮未部署或执行消费端新增案例服务／LLM验收，不扩写此前208/208 ProcessEngine记录。2_2未提升。

## 2026-12-10 上游DOC 2_2接入

上游Sparrowzz已原样新增 `Examples/DOCTechNote/2_2.rssbundle`，当前212个bundle、60个未支持独立入口、576个片段。
保留p105相间故障、76保护器和77计量器，Normal／Newton原生门禁核对35个实际开断及0／0.1秒时刻。
冻结Newton／exact，最终1170节点最大归一化复电压误差1.47e-6，原位与改名搬移Parquet一致。
见[发布证据](../eig-rs/sparrowzz/dss/rssbundle/doc_2_2_publication_evidence.md)。需匹配本轮故障绑定与保护重算修复的binary，
重启产生新snapshot后另行验收；本轮未部署、未执行新增案例服务／LLM验收，不扩写此前208/208记录。


## 2026-12-11 214案例消费端同步

当前214/214案例已通过本项目真实ProcessEngine投影，8类profile代表运行通过；相比210案例新增DOC 2_1、DOC 2_2、RunVplot和基础SeasonTarget。运行中的服务须使用匹配binary重启才能加载新snapshot。
AOE包现已统一为 `control_models`，完整引擎门禁通过；Agent bundle为 `v5.2.1`，显式版本配置须匹配。逐案例真实LLM旅程与正式部署未执行，见[验收与边界](docs/development-status.md#2026-12-11-aoe-control_models格式修复)。
