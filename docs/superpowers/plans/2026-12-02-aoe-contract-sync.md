# AOE current contract synchronization

**Goal:** 对齐当前只读 `SPARROWZZ_DIR/dss/docs/aoe_custom_strategy.md` 与机器 catalog，保留 zjudss 稳定资源 ID、不可变 artifact 和用户最终确认边界。

**Scope:** 同步现有本地 ZIP 策略资源链路。多包绑定界面等待用户偏好；远程 URL、显式服务器根与 Rust-only continuation/projected-stream 能力不据文档更新自动授予 Agent。

**Baseline:** 开始时所有既有修改保留；本轮前 tracked diff 备份为 `/tmp/zjudss-aoe-sync-before.diff`。禁止修改、checkout 或构建改写 sparrowzz 工作树。

1. [x] 包合同：使用 `psa.aoe.strategy.bundle` + `schema_version=1`，有序 models、可选 case、严格字段/路径/hash，旧 schema 拒绝；同步 Agent 生成包与上传摘要。
2. [x] 点表合同：非 command 的 delay_s 必须为空，保留其他现行 kind/phase/同步模型约束；行为红绿回归。
3. [x] 研究合同：支持 TIME/STATIC/EVENT；移除已过期的策略 fault/trace 组合限制；补齐 audit/source 选择、未启用条件和解绑清理；同步 UI 与测试快照。
4. [x] Agent bundle：同步 skill 及版本/hash，不注入全套文档；准确说明当前产品能力与引擎扩展边界。
5. [x] 真实门禁：对照当前 schema/结果列/审计与来源收据更新 AOE 发行回归，以当前可用真实引擎验证；不把旧二进制不兼容记为成功。
6. [x] 同步当前设计文档和功能目录；运行相关 Rust/前端/构建/覆盖检查，独立复审本轮增量。保留全仓五项既有资源 loader 失败的准确状态。

## Contract rulings

- Current `catalog/README.md` requires strict study_facades version 2 and rejection of version 1; an initial v1/v2 compatibility draft was replaced after reading that explicit requirement. Package schema_version remains independently 1.
- Conditional roots and when/unless/anyEnabledRow reject unknown fields; the current app materializes exactly one enabled=true row from its owned ZIP binding.
- Preserve pre-existing formatting in unrelated cosim_runs/cosim_runtime/migrations tests; record global fmt differences and check this increment's Rust files separately.

## Verification record

- Red→Green：统一包/可选 case/声明读取/非 command delay、归一化路径、模式与侧车、条件例外、严格 v2/未知字段均已观察预期失败并通过修复。
- Frontend: Vitest 327/327, production build, Playwright 34/34.
- Backend: bundle7, study9, condition3, real resource tree plus directory publish/reject checks green; all-target/all-feature Clippy green. Full final suite:658passed,5pre-existing engine_resources failures,0ignored; recorded in /tmp/zjudss-aoe-sync-backend-final.log.
- Real gate: /tmp/zjudss-aoe-sync-release-final.log; 1 test/7 actual ProcessEngine runs, JSON report in target/release-integration/aoe-strategy-report.json.
- PR coverage: 436/436 feature evidence,381/381 public contracts; new regression mappings added.
- Scoped rustfmt and diff whitespace pass. Global fmt differences are confined to pre-existing unrelated cosim tests and retained, as ruled above.
- Independent reviewer has no unresolved findings. No commits/pushes, upstream resource tree and official engine binary untouched.
