# 0420: 审计 tool orchestration 主线完整性，确认工具链已进入事件流闭环

按照 `claude-code-best` 主线对齐计划，这次进入第 2 包：

- Tool orchestration 事件流完整性审计

这次仍然没有改行为代码，只做了一件事：

- 把 `xagents` 当前工具主链到底已经统一到什么程度，写成仓库内文档

## 1. 为什么第 2 包不是直接改代码

因为如果先不把工具主链写清楚，后面很容易误判两种情况：

### 误判 1：以为工具系统还只是“有几个工具”

实际上不是。

当前仓里：

- 工具请求
- 权限审批
- 工具启动
- stdout chunk
- 完成
- 失败
- merge
- replan

已经都在主路径里。

### 误判 2：以为 trace / replay 还看不见工具行为

实际上也不是。

`session` 这边已经把工具事件接到：

- trace id
- trace node
- summary outcome

里了。

所以这次先审清楚，是为了避免后面又把注意力浪费在“证明已有能力存在”上。

## 2. 这次确认的主链事实

### 1. `core` 已经有完整工具事件协议

这次先从 `core` 看 execution event。

当前明确有：

- `ToolCallRequested`
- `ToolCallApproved`
- `ToolCallDenied`
- `ToolCallStarted`
- `ToolCallStdoutChunk`
- `ToolCallCompleted`
- `ToolCallFailed`
- `MessageMerged`

这说明工具系统不是几段松散逻辑，而是已经有完整协议。

而且 `ExecutionState::transition(...)` 也已经显式消费这些事件，说明它们不是纯日志，而是状态机的一部分。

### 2. `runtime` 已经把工具链放进 turn loop

这次补读 `runtime` 之后，主路径非常清楚：

1. worker 产出 `ToolCall`
2. 写 `ToolCallRequested`
3. 过 `PermissionGate`
4. allow 时写 `ToolCallApproved`
5. deny 时写 `ToolCallDenied`
6. 执行时写 `ToolCallStarted`
7. 有 stdout 时写 `ToolCallStdoutChunk`
8. 成功时写 `ToolCallCompleted`
9. 成功后写 `MessageMerged`
10. 成功后写 `TaskStepCompleted`
11. 失败时写 `ToolCallFailed`
12. 失败后构造 `CoordinatorObservation::ToolFailure`

所以工具调用已经明确在主循环内部，不是外围 helper。

### 3. `ToolResult` 已经是主链输入，不只是日志载体

这一点也很关键。

当前成功路径里，`ToolResult` 会被用于：

- `ToolCallCompleted { result }`
- `merge_result(...)`
- `replan_request_from_tool_result(...)`

也就是说，工具返回值已经直接影响：

- 持久化事件
- 用户可见 merge 结果
- 后续 coordinator/planner 再规划

这已经是主线意义上的结构化消费。

### 4. 失败和拒绝会重新回到 coordinator / planner

这次不是只看成功路径，也重点看了失败和拒绝。

确认结果是：

- deny 不只是写 `ToolCallDenied`
- fail 不只是写 `ToolCallFailed`

runtime 还会继续构造：

- `CoordinatorObservation::PermissionDenied`
- `CoordinatorObservation::ToolFailure`
- `CoordinatorObservation::Timeout`

再交回 coordinator / planner。

所以工具失败已经不是日志终点，而是 turn loop 的再规划输入。

## 3. `session` 这边已经接到哪里

这次另一个重要确认，是 `session` 并没有把工具事件丢掉。

### 1. trace id 已覆盖关键工具事件

当前这些事件都能进入 trace：

- `ToolCallRequested`
- `ToolCallApproved`
- `ToolCallDenied`
- `ToolCallStarted`
- `ToolCallStdoutChunk`
- `ToolCallCompleted`
- `ToolCallFailed`
- `MessageMerged`

这意味着工具链不是“落盘了但 trace 不可见”。

### 2. trace node 已有工具摘要

`session` 当前会给工具事件生成节点摘要，例如：

- 工具名
- call id
- 参数 preview
- stdout chunk preview
- completed output preview
- failed error kind / message

所以调试和回放时，工具行为已经有可读语义。

### 3. summary outcome 也会感知工具结果

当前 `PlanningTraceSummary` 会把工具结果至少分成：

- `tool_completed`
- `tool_failed`
- `tool_denied`

这说明工具行为不仅能回放，也已经能进入 summary outcome。

## 4. 这次最终怎么归类

文档把当前工具主线分成三类：

### A. 已完整进入主链

- request / approval / denial / start / stdout / completed / failed
- permission gate
- `ToolResult` 的 merge 与 replan 消费
- trace / replay / summary 的核心覆盖

### B. 已有事件，但表达仍偏轻量

例如：

- `ToolCallStdoutChunk` 目前更多是 preview
- `ToolCallCompleted` 在 summary 里主要体现为 `tool_completed`
- `MessageMerged` 仍然承担了很多工具成功后的对外语义

这不是错误，只是说明当前更偏“链路完整”，而不是“极细粒度工具模型”。

### C. 后续值得继续盯住的点

主要有两个：

1. 工具成功后的独立语义是不是还需要更强边界
2. 是否真有必要把某些工具语义提升成新的 first-class analytical contract

当前这两个问题都还不比第 3 包 compaction 审计更优先。

## 5. 这次审计的真正结论

这次最大的结论不是发现了一个大洞，而是确认：

- 工具 orchestration 这条主线已经站得比较稳

也就是说，接下来不应该再把主要注意力放在：

- 证明工具有没有进事件流
- 再做一轮 protocol/schema 可见性扩展

而应该继续按计划进入：

- 第 3 包 compaction 行为边界审计

因为相比工具链，compaction 更可能出现“代码很多，但主线意义上还没收口”的情况。

## 6. 这次新增了什么

新增文档：

- `notes/tool-orchestration-mainline-audit.md`

它明确写了：

- 当前工具事件协议
- runtime 主路径
- `ToolResult` 如何进入 merge 与 replan
- replay / trace / summary 当前覆盖到哪里
- 现有能力的三类归档

## 7. 这次没有做什么

这次没有改：

- `core`
- `runtime`
- `session`
- `protocol`
- `cli`

也没有去补新的工具字段、schema、group-by 或测试维度。

因为这次目标只是把主线完整性写准。

## 8. 验证

这次仍然保持最小验证：

```bash
cargo fmt --check
```

以及静态核对：

- `crates/core/src/lib.rs`
- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`

中与工具主线相关的实现。

## 9. 对下一步的直接影响

既然这次确认工具链已经基本进入主线闭环，那么下一步更应该进入：

- 第 3 包 compaction 行为边界审计

而不是又回头去做：

- tool protocol 清理
- protocol/schema 暴露扩展
- 仅仅为了 trace 更漂亮的工具可见性微调

这也是这次审计真正想固定下来的优先级。
