# 0532: runtime serial tool batch foundation

## 背景

Phase 38 之前已经把 `post_turn` hook、deferred cancel 和 stop driver 打通了，但 worker turn 里的 tool path 仍然默认“一次 turn 只跑一个 tool call”。

如果后面要继续推 richer orchestration，这里至少要先有一条最小主线，证明：

- 同一个 worker turn 里可以承载多个 tool call
- replay 能看清每个 call 的边界
- failure / cancel 会在中途截断后续 call

这次提交只补这条 foundation，而且故意不做 public surface。

## 主要目标

把一个 worker turn 的 tool 路径扩成：

1. 支持 runtime-private 的 serial tool batch
2. 按严格顺序串行执行
3. 继续复用现有 per-call 事件
4. 在首个 failure 或 cancel 处立即中止

同时明确一个安全边界：

- **不支持 mid-batch pending approval**

也就是说，这一刀只支持 auto-approved batch item；如果 batch 里有需要审批或被拒绝的 call，会在执行前整体拒绝。

## 改动概览

### `crates/runtime/src/lib.rs`

新增了一个 runtime 私有 worker prompt：

```text
__runtime_serial_tool_batch__
shell:printf 'first batch call\n'
shell:printf 'second batch call\n'
```

它不会暴露给 CLI、protocol 或 session contract，只在 runtime/tests 内部识别。

解析后，worker 会拿到一个私有 `SerialToolBatch`，然后在同一个 worker turn 里按顺序执行其中的 `ToolCall`：

- 统一先做 auto-approval 预检查
- 再逐个 call 发出现有事件：
  - `ToolCallRequested`
  - `ToolCallApproved`
  - `ToolCallStarted`
  - `ToolCallStdoutChunk`
  - `ToolCallCompleted` 或 `ToolCallFailed`

如果第二个 call 失败或被取消：

- 第一个 call 的 completed lineage 会保留下来
- 第二个 call 会留下自己的 failed lineage
- 第三个及后续 call 不再执行

成功时，这个 worker turn 只在 batch 全部跑完后再合并一次 `MessageMerged` / `TaskStepCompleted`，避免中间某个 call 成功就提前把整个 step 标成完成。

这一刀还顺手把 timeout tool lineage 补平：

- runtime main path 在 `SessionTimedOut` 之前显式落 `ToolCallFailed { kind = Timeout }`
- approved-pending path 也一样

这样现在 timeout replay 不会只剩 session 级终态。

### `notes/claude-code-best-mainline-plan.md`

把 Phase 38 的这条子项写实：

- 已落地 runtime-only serial tool-batch foundation
- 没有新增 public CLI / protocol surface
- 不是并行工具执行
- 不支持 mid-batch pending approval

## 关键知识

### 1. 多 tool call 不等于并发

很多时候真正缺的不是 parallel scheduler，而是**同一个 turn 里多个 call 的严格顺序语义**。

如果 stdout 归属、失败截断和 replay 边界都还没锁住，就直接做并发，后面会很难补 trace 语义。

所以这次先把串行 foundation 固定下来，是更稳的顺序。

### 2. private syntax 适合做 runtime 竖切片

当目标只是验证 runtime 内部 orchestration 能不能站住时，先用 private worker prompt 很有价值：

- scope 窄
- 不会过早承诺用户契约
- 测试可以直接覆盖真实 runtime 主路径

等语义稳定后，再决定要不要提升成 planner artifact、CLI surface 或 protocol contract。

## 补充知识

### 1. 为什么先做统一 auto-approval 预检查

如果 batch 跑到一半才碰到 `Pending`：

- 前半段已经执行
- 后半段卡在审批
- replay、resume 和 control request 语义都会一起复杂化

这次先明确“不支持 mid-batch pending approval”，就能把 slice 收在 runtime-only foundation，而不是顺手把 approval orchestration 一起拖进来。

### 2. 先复用 per-call 事件，比先发明 batch-level 事件更值

这一刀没有新增 `ToolBatchStarted` / `ToolBatchCompleted` 一类事件。

因为 replay 现在最需要的是：

- 每个 call 何时开始
- 哪个 call 发了 stdout
- 哪个 call 失败
- 失败前已经有哪些 call 完成

先把这些既有边界用好，再考虑要不要新增 batch-level event，会更稳。

### 3. batch turn 仍然要吃到既有 post-turn / replanning 语义

review 里实际抓到了两个回归风险，这次也一起收掉了：

- batch turn 不能把 `PostTurnHookContext.tool` 置空，否则现有 stop/cancel hook 会失效
- batch 成功后不能只把最后一个 tool result 喂给 coordinator，否则前面 call 的 follow-up 机会会丢

现在两条都已经修正：

- batch turn 仍然会带 worker tool metadata 进入 post-turn hook
- batch 成功后会把每个成功 tool result 都按既有 `ToolSuccess` 语义送回 coordinator/planner

## 验证

跑过：

```bash
cargo test -p xagents-runtime --lib serial_tool_batch -- --nocapture
cargo test -p xagents-runtime --lib timed_out_shell_process_does_not_keep_running -- --nocapture
cargo test -p xagents-runtime --lib approved_pending_tool_timeout_preserves_tool_failure_lineage -- --nocapture
cargo test -p xagents-runtime --lib
cargo fmt --all --check
git diff --check
```

## 未覆盖项

- 不做 public CLI / protocol / session contract
- 不做真正并行 tool execution
- 不做 mid-batch pending approval / approve / deny flow
- 不做 batch-level analytics、ops 或 UI surface
