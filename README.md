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

引擎与机器目录提供 Normal、辐射状、Newton 三算法的通用 `ds_pf` / `ds_qsts` 入口，DSS 执行路由、固定门面 `ignoredParameters` 与消费端同步状态见 [引擎算法与产品配置对照](docs/engine-solver-configuration.md)。产品的研究发现与参数卡以启动时加载的 snapshot 为准，资源树更新后需用匹配 binary 重启生效。

2026-12-11 验证基线为 214 个已发布 bundle 的 214/214 真实 `ProcessEngine` 投影与 8 类 profile 代表运行；DOC 1_1/1_2/2_1/2_2、RunVplot 与基础 SeasonTarget 均复用既有 `dss_execution`／40 表门面，AOE 策略包使用 `control_models`、Agent bundle 为 `v5.2.1`。实际案例数量由启动 snapshot 动态发现；真实 LLM 旅程、HELICS 与正式部署独立验收，详见 [当前验证基线](docs/development-status.md#当前验证基线)。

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
当前验证基线与停止边界见 [开发状态](docs/development-status.md#当前验证基线)；HELICS、真实 LLM 长测与正式部署独立验收。

普通 PR 使用 Scripted LLM 和 ScenarioEngine 走生产前后端代码路径；候选发布另以 `LLM_PROVIDER` 选择的真实模型和运行时构建的
eig-rs 当前默认分支验证外部依赖。测试分层、覆盖率定义和当前数量见
[自动化集成测试设计](docs/integration-testing-design.md)。

## 文档入口

- [开发状态与关键决策](docs/development-status.md)：当前实现、硬边界和已验证结果。
- [架构决策、踩坑与文档清理记录](docs/ARCHITECTURE_DECISIONS.md)：从历史计划和设计规格提炼的长期决策、约束与教训。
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

历史实施计划与设计规格已归档清理，关键决策与踩坑见 [架构决策与文档清理记录](docs/ARCHITECTURE_DECISIONS.md)；
发生差异时以上述当前文档和代码为准，原计划/规格原文可从 git 历史恢复。
