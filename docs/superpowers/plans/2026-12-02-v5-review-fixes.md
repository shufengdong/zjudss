# V5 review fixes implementation plan

> **For agentic workers:** Use systematic-debugging and test-driven-development for each repair. Independent backend repairs may run in parallel; integrate and verify together.

**Goal:** 修复本次审核确认的六项 V5 缺陷。

**Architecture:** 沿用现有事务、结果合同、执行输入树和 durable 消息机制。仅修复已确认的错误，不增加公共路由或权限。

**Tech Stack:** Rust/Diesel/Axum、React/TypeScript/Vitest。

**Spec:** 本次代码审核的六项发现及用户“修复”指令；当前设计文档仍为权威来源。

## Global constraints

- 在 master 修改，不创建 worktree，不提交或推送；保留用户已有的两个未跟踪文档。
- 所有引擎调用经过 adapters；repository 验证 UserId；工具限制当前会话。
- artifact 正文不可变；删除保持 tombstone 与引用计数事务一致。
- 公共行为修复同步当前设计文档、功能目录与行为测试。

## Review focus

- 单结果删除与整次联仿运行删除后均可执行 GC，重启不受残留外键阻塞。
- 相同三相结果按相别一一匹配；未知或不唯一结果键失败关闭。
- AOE 再次运行保留策略类型并验证实际输入目录/Parquet。
- 同用户其他会话与跨用户策略 ID 均不可被当前工具读取或修改。
- 策略绑定/解绑后配置卡 revision 同步；ZIP 下载实际触发保存且错误可见。

## Tasks

1. **HELICS 删除与 GC**
   - [x] 在现有运行删除/结果删除测试中复现删除后 GC 外键失败。
   - [x] 在删除事务内清空关联审计 artifact 引用，保留审计 hash。
   - [x] 验证单结果、整次运行、会话删除与共享引用。
2. **HELICS 数据集比较**
   - [x] 用三相结果复现遗漏 phase 的比较主键。
   - [x] 使用结果身份合同，防止多对多错误对齐。
   - [x] 验证兼容性、实际差值或执行边界及既有运行比较。
3. **AOE 再次运行**
   - [x] 用策略脚本再次运行复现错误输入物化。
   - [x] 保留 frozen input 类型并交给 ExecutionInputStrategy。
   - [x] 验证实际解包文件和 strategy_dir/enabled 表及无策略回归。
4. **策略工具**
   - [x] 测试同用户跨会话读取/绑定拒绝及不产生副作用。
   - [x] 校验当前会话后操作，并发布绑定/解绑后的 StudyConfigCard。
   - [x] 测试 durable 卡片 revision 和配置确认使用新 revision。
5. **策略 ZIP 下载**
   - [x] 点击按钮复现没有保存下载。
   - [x] 复用对象 URL/anchor 保存并展示失败。
   - [x] 验证保存文件名、释放 URL 与失败提示。
6. **集成验证与记录**
   - [x] 更新当前设计文档、功能目录和本计划状态。
   - [x] 运行 Rust fmt、Clippy、e2e-test；运行 Vitest、生产构建与必要浏览器旅程。
   - [x] 运行功能追溯门禁；区分本次结果、既有失败与未运行真实依赖。
   - [x] 对最终 diff 做独立复审，报告修复及验证结果。

## Verification record

- RED：删除/GC 外键、策略再次运行、跨会话工具、缺失配置卡事件、ZIP 未保存、三相九行比较、物理单位缺失均已观察到预期失败。
- GREEN：删除/迁移/共享引用、AOE 再次运行与工具、ZIP 行为回归通过；最终比较默认 6/6、真实 ProcessEngine 7/7。
- Rust fmt 与全 target/all feature Clippy 通过；Vitest 326/326、生产构建、Playwright 34/34、PR 功能证据 436/436 通过。
- 未过滤全后端 636 通过/5 既有 engine_resources 失败；失败名称与原因记录于 docs/development-status.md，不放宽校验。
- 独立复审提出的真实 Parquet metadata 兼容问题已修复并补回归，复审无剩余可操作发现。
- Ruling：用户已授权修复审核中明确的六项问题，直接执行；按 AGENTS.md 在 master 工作，不创建 worktree、不提交或推送。
