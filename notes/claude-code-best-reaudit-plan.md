# `claude-code-best` 重审执行计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` or `superpowers:executing-plans` for follow-up implementation. 这份文档本身不是实现计划，而是“重新审核 `xagents` vs `claude-code-best`”的执行计划与本轮执行记录。步骤使用 checkbox 语法跟踪。

**Goal:** 重新审核 `xagents` 当前实现，围绕 `claude-code-best` 的命令面、接口面和深层运行时实现生成一份可执行的 gap list。

**Architecture:** 先冻结当前主线实现，不继续顺着最近的 runtime 小 phase 往前写功能；改为对 `claude-code-best` 做命令面、接口面、query/tool/control-plane 深层实现的结构化对照，再把结论落成 gap list 和下一阶段建议。输出分成两份：本计划记录审计方法与执行状态，`gap list` 记录最终差距与优先级。

**Tech Stack:** Rust (`xagents`), TypeScript/Bun (`claude-code-best`), Markdown 审计文档。

---

## 审计范围

- 目标实现：
  - `/Users/dev/workspace2/agents_research/xagents`
- 参考实现：
  - `/Users/dev/workspace2/agents_research/claude-code-best`

本轮只做以下三层：

1. 命令面
2. 接口 / 控制面
3. 深层运行时实现

本轮不做：

- 新功能实现
- CLI 表层兼容重写
- protocol/schema 继续扩张
- bridge/remote 新协议设计

## 基线材料

### `xagents`

- `README.md`
- `notes/claude-code-best-mainline-plan.md`
- `notes/claude-code-best-breakdown.md`
- `crates/cli/src/main.rs`
- `crates/runtime/src/lib.rs`

### `claude-code-best`

- `README.md`
- `package.json`
- `src/commands.ts`
- `src/types/command.ts`
- `src/query.ts`
- `src/query/stopHooks.ts`
- `src/services/tools/toolOrchestration.ts`
- `src/main.tsx`
- `src/remote/RemoteSessionManager.ts`

## 执行 Checklist

### Task 1: 固定审计边界

**Files:**
- Read: `notes/claude-code-best-mainline-plan.md`
- Read: `notes/claude-code-best-breakdown.md`
- Read: `crates/runtime/src/lib.rs`
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/README.md`

- [x] 确认本轮不是继续实现 runtime phase，而是改做差距重审。
- [x] 固定审计三层：命令面 / 接口面 / 深层实现。
- [x] 明确本轮输出是“计划 + gap list”，不是新的功能提交。

### Task 2: 命令面对照

**Files:**
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/src/commands.ts`
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/src/types/command.ts`
- Read: `crates/cli/src/main.rs`

- [x] 盘点 `claude-code-best` 的命令装配模式：slash command registry、prompt/local/local-jsx、fork/immediate 等。
- [x] 盘点 `xagents` 当前命令面：process-level clap subcommands、trace/query/schema 等。
- [x] 记录命令面差距，不把“命令多”误写成“主线更完整”。

### Task 3: 接口 / 控制面对照

**Files:**
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/src/remote/RemoteSessionManager.ts`
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/src/types/command.ts`
- Read: `crates/runtime/src/lib.rs`
- Read: `README.md`

- [x] 盘点 `claude-code-best` 的 control-plane interface：remote session、control request/response/cancel、viewer-only/reconnect。
- [x] 盘点 `xagents` 当前 interface：`start_task*`、`continue_session`、`resume_session`、pending approval、live attach/reconnect、claim-aware inspection。
- [x] 区分“同进程 runtime-only control surface”和“真正远端/跨进程 control plane”。

### Task 4: 深层运行时实现对照

**Files:**
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/src/query.ts`
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/src/query/stopHooks.ts`
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/src/services/tools/toolOrchestration.ts`
- Read: `/Users/dev/workspace2/agents_research/claude-code-best/src/main.tsx`
- Read: `crates/runtime/src/lib.rs`
- Read: `crates/session/src/lib.rs`

- [x] 盘点 `claude-code-best` query loop 中与 runtime 主链强相关的部分：turn loop、token budget、tool orchestration、post-turn hooks、session/remote reconnect。
- [x] 盘点 `xagents` 已对齐部分和未对齐部分。
- [x] 明确哪些差距是“深层实现缺口”，哪些只是“CLI/UI 表层缺口”。

### Task 5: 生成 gap list

**Files:**
- Create: `notes/claude-code-best-gap-list.md`

- [x] 按优先级整理 gap，不写成平铺列表。
- [x] 每条 gap 都指向参考仓和当前仓的具体代码落点。
- [x] 明确“已对齐 / 部分对齐 / 明显缺失”。
- [x] 给出下一阶段建议主题，但不直接展开成新的实现 phase。

## 本轮执行结果

本轮已完成上述五个任务。输出文档为：

- `notes/claude-code-best-reaudit-plan.md`
- `notes/claude-code-best-gap-list.md`

后续如果继续执行，应以 `notes/claude-code-best-gap-list.md` 为主输入，把下一阶段切成少量主题，而不是重新从最近 commit 惯性继续扩 runtime 小 patch。
