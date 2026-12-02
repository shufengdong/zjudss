# 动态投影合同兼容 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 按当前目录校验器规则加载旧动态 profile 与 current_facade 别名，使 202 个案例接受严格资源合同检查。

**Architecture:** 普通 profile 继续精确匹配门面；仅声明的旧动态入口接受 30 输入/16 结果前缀。别名从已验证 base 展开，校验完整尾部扩展、重排诊断输出，再走原有 profile 校验。隔离无效条目并保留稳定诊断。

**Tech Stack:** Rust、serde_json、现有资源快照与集成测试。

**Spec:** 当前只读 `sparrowzz/dss/docs/catalog/validate_catalog.py` 的 `expand_case_projection_profiles` 与 `validate_case_projections`；`docs/agent-prompt-skills-design.md` 和 `docs/api-design.md`。

## Global Constraints

- 保留 master 和上游只读资源树，不改变资源 schema 版本或严格案例门禁。
- 旧动态例外仅适用于 `dss_dynamic_plan_v1` / `ds_dss_dynamic_plan` / `project_dss_dynamic_plan` / `ds_network_dynamics` 的 30 输入、16 结果前缀。
- `profileAliases` 只允许 base、contract=current_facade、projectorOutputExtensions；扩展精确等于当前门面尾部。
- 单一尾部 diagnostic 保留原身份并改为最后位置；base 与 alias 的输入、结果、输出和映射均由同一快照冻结。

## Review Focus

- 别名不可覆盖已有 id，且不得经禁用或无效 base 绕过校验。
- 别名依赖顺序不影响结果；循环和缺失 base 必须终止并报告。
- 普通 profile 的任意前缀仍被拒绝，旧动态前缀篡改也被拒绝。
- 缺少、重复、重排或含未知字段的扩展不得被忽略。
- 发布后移除原资源树仍可恢复别名合同及案例可导入状态。

## Task 1: 动态前缀与别名兼容

**Files:** `backend/src/engine_resources/projections.rs`、新增 `projections/aliases.rs`、`backend/tests/engine_resources.rs`；对应 API/Agent/测试/状态文档和功能目录。

**Interfaces:** 保持 `CaseProjectionRegistry::from_catalogs` 与 `get_enabled`；增加私有别名解析/展开函数，结果仍为 `CaseProjectionProfile`。

- [x] 写旧动态前缀、合法 current_facade 别名、非法字段/尾部/base/循环、不可覆盖及冻结重载回归，运行并确认合法场景修复前失败。
- [x] 实现受限动态前缀及有界、顺序无关的别名展开；原 profile 校验继续执行。
- [x] 运行全部资源/案例/上传测试及完整后端、fmt、Clippy 和 PR 追溯；真实 projector 检查与当前二进制不兼容分别报告。
- [x] 更新当前设计与功能目录，做一次独立复审并处理重要问题。
- [x] 按本会话授权本地提交，不 push；记录实际验证状态与未闭合项。

## Rulings

- 使用上游可执行校验器明确发布的兼容规则修复当前代码；不将旧 README 的“全量相等”解释为拒绝其已发布的旧动态合同。
- 依照用户的连续执行与既有提交授权在当前 master 内联推进，不新增 worktree 或审批步骤。

- Ruling: 非空目录 ID 只用于查找，允许连字符；函数、projector 和输出 alias 仍按 RSS 符号校验，与上游用途一致。
- Ruling: 无效定义/base/cycle 按 profile 隔离；ID 覆盖、空 ID 或错误别名表结构使目录整体失败，避免身份不确定。
- 复审发现原有输出位置/id 校验缺口；新增两项红绿测试后在 base 校验中强制有序身份，复审确认关闭。
- 实际验证：旧动态 31 输出、V14 36 输出均通过；真实 202/202 projector 和全部 7 个被引用 profile 代表运行通过。

- 最终验证：完整后端 672 通过、零失败；严格 Clippy/格式/PR 功能追溯通过。本地提交作为该计划的完成记录。
