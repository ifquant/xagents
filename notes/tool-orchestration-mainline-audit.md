# Tool Orchestration 主线完整性审计

## 目的

这份文档是 `claude-code-best` 主线对齐计划的第 2 包输出。

目标不是证明 `xagents` “有没有工具系统”，而是更具体地回答：

- 工具调用是否已经完整进入统一事件流
- runtime 是否始终消费结构化 `ToolResult`
- replay / trace summary 是否会丢失关键工具行为语义
- 当前还剩哪些点没有真正成为统一主链的一部分

本次只看：

- `crates/core/src/lib.rs`
- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`

不扩到 `protocol/schema` 或 CLI 输出层。

## 结论先行

当前 `xagents` 的工具主链已经相当完整。

更准确的判断是：

- “工具有没有进入主链”这件事，已经基本成立
- 当前更值得关注的是“哪些工具事件语义已经完整进入 replay / trace / replan 闭环，哪些还只停在日志层或 outcome 层”

所以这包的结论不是“工具主链还没建起来”，而是：

- 工具主链已经建起来
- 但仍要区分已完整收口的部分和仍偏轻量表达的部分

## `core`：事件协议已经覆盖完整工具生命周期

`core` 里的 `ExecutionEvent` 当前已经显式覆盖：

- `ToolCallRequested`
- `ToolCallApproved`
- `ToolCallDenied`
- `ToolCallStarted`
- `ToolCallStdoutChunk`
- `ToolCallCompleted`
- `ToolCallFailed`
- `MessageMerged`

并且 `ToolCallCompleted` 会携带完整 `ToolResult`。

这说明工具系统不是一组散落函数，而是已经有一套完整事件协议。

从 `ExecutionState::transition(...)` 也能看出：

- 请求会把状态推进到 `WaitingForApproval`
- 启动工具会推进到 `RunningTool`
- 完成后回到 `Running`
- 拒绝或失败会进入失败路径

也就是说，工具事件不只是“留痕”，还参与 runtime 状态机。

## `runtime`：工具执行路径已经进入主循环

### 当前统一路径

在 `runtime` 里，worker 走到工具分支后，主路径当前是：

1. 写 `ToolCallRequested`
2. 经过 `PermissionGate`
3. 允许时写 `ToolCallApproved`
4. 拒绝时写 `ToolCallDenied`
5. 启动执行时写 `ToolCallStarted`
6. 有 stdout 时写 `ToolCallStdoutChunk`
7. 成功时写 `ToolCallCompleted`
8. 成功后写 `MessageMerged`
9. 成功后写 `TaskStepCompleted`
10. 失败时写 `ToolCallFailed`
11. 失败时写 `TaskStepFailed`
12. 超时会转成 timeout 观察并重新回 coordinator

这说明工具调用不是 runtime 外围行为，而是和：

- permission
- merge
- queue follow-up
- replan

一起处在同一条 turn loop 主链里。

### runtime 始终消费结构化 `ToolResult`

当前成功路径里，runtime 会直接拿结构化 `ToolResult` 做两件关键事：

1. 写入 `ToolCallCompleted { result }`
2. 用 `merge_result(...)` 生成 merged 内容

同时，工具成功后的再规划输入不是自由文本硬拼，而是通过：

- `replan_request_from_tool_result(...)`

把 `ToolResult` 转成结构化 `ExternalObservationRequest`。

这说明 `ToolResult` 已经不仅是日志载体，也是后续 coordinator/planner 路由的输入。

### 失败和拒绝不会停在日志层

当前失败与拒绝路径并不是“写完事件就结束”。

runtime 还会继续构造：

- `CoordinatorObservation::PermissionDenied`
- `CoordinatorObservation::ToolFailure`
- `CoordinatorObservation::Timeout`

并把这些 observation 再喂回 coordinator / planner。

这点很关键，因为它说明工具失败已经进入：

- 事件流
- turn loop
- replan 主链

而不是只停在错误日志。

## `session`：工具事件已经进入 replay / trace 主链

### trace id 覆盖齐全

`session` 的 `planning_trace_id_for_event(...)` 当前已经覆盖：

- `ToolCallRequested`
- `ToolCallApproved`
- `ToolCallDenied`
- `ToolCallStarted`
- `ToolCallStdoutChunk`
- `ToolCallCompleted`
- `ToolCallFailed`
- `MessageMerged`

这说明工具链路已经不是“事件存在但 trace 丢了”，而是确实进入了 planning trace 组织。

### trace node 语义也已经存在

`describe_trace_event(...)` 会把这些事件映射成可读 trace node：

- `ToolCallRequested`
- `ToolCallApproved`
- `ToolCallDenied`
- `ToolCallStarted`
- `ToolCallStdoutChunk`
- `ToolCallCompleted`
- `ToolCallFailed`
- `MessageMerged`

并生成摘要，例如：

- tool 名称
- call id
- 参数 preview
- stdout chunk preview
- completed output preview
- failure error kind / message

所以从 trace 视角看，工具链已经不是黑箱。

### summary outcome 也会感知工具结果

`PlanningTraceSummary` 当前会把：

- `ToolCallCompleted` 映射成 `tool_completed`
- `ToolCallFailed` 映射成 `tool_failed`
- `ToolCallDenied` 映射成 `tool_denied`

这说明至少在结果层面，工具行为已经稳定进入 summary。

## 当前能力重新分类

按照这次审计，工具主线能力应该分成三类。

### A. 已完整进入主链

以下部分已经进入：

- tool request / approval / denial / start / stdout / completed / failed 事件
- permission gate 作为工具主链的一部分
- `ToolResult` 作为 runtime merge 与 replan 的结构化输入
- tool 成功后的 `MessageMerged`
- tool 失败 / 拒绝 / 超时后的 coordinator observation 回流
- trace id、trace node、summary outcome 对核心工具事件的覆盖

这部分不应再被当成“仍未进入主链”的空白。

### B. 已有事件，但表达仍偏轻量

以下部分已经存在，但表达仍偏 summary / preview 风格：

- `ToolCallStdoutChunk` 进入 trace，但更多是 preview，不是 richer streaming model
- `ToolCallCompleted` 在 trace summary 中主要体现为 `tool_completed`，而不是更细粒度工具语义
- `MessageMerged` 仍然是工具结果进入用户可见输出的主要抽象，工具后续语义更多由 merge 后文本承担

这些不是漏洞，但它们说明当前 replay / trace 更强在“链路完整”，而不是“工具语义极细粒度恢复”。

### C. 仍值得后续盯住的点

本次没有发现“明显旁路”，但有两个值得后续实现继续盯住的点：

1. 工具成功后的语义主要还是通过 `MessageMerged` 对外呈现  
   这意味着如果后续要做更强的 post-tool reasoning，可继续判断是否需要保留更独立的 tool-result consumption boundary。

2. trace / summary 对工具事件是完整的，但当前更偏行为回放和结果分类  
   如果未来要把某类工具行为当成更强的控制信号，再考虑是否需要新增 first-class trace dimension，而不是现在就往 `protocol/schema` 扩维。

## 对三个核心问题的回答

### 1. request / approval / start / stdout / completed / failed 是否都稳定落盘

答案是：

- 是，核心事件已经完整落盘

并且它们不只是存在于 `core` 类型里，`runtime` 主路径真的会逐段写这些事件。

### 2. runtime 是否始终消费结构化 `ToolResult`

答案是：

- 主成功路径上，是的

`ToolResult` 会被用于：

- `ToolCallCompleted`
- merge
- replan request 构造

因此它不是只用于日志，而是真正进入后续主链逻辑。

### 3. replay / trace summary 是否会丢失关键工具行为语义

答案是：

- 不会丢掉核心链路语义
- 但表达仍偏完整链路 + 结果分类，不是极细粒度工具模型

也就是说，当前不存在“工具路径做了，但 replay 看不见”的大洞。

更准确的说法是：

- 工具链路的结构化恢复已经成立
- 只是还没有必要把每类工具结果都提升成更细的 first-class analytical contract

## 这包审计的结论

对齐 `claude-code-best` 主线时，工具系统当前不是最危险的缺口。

相比之下，它已经属于：

- 主链已建立
- replay / trace 已接上
- replan 已接上

的部分。

所以接下来的重点不应该是：

- 再去证明工具链有没有进主线

而应该是：

- 后续是否存在某些更细粒度工具语义需要成为控制信号
- 以及这类需求是否真的比 compaction 行为边界更优先

按当前主线顺序，答案仍然是：

- 先进入第 3 包 compaction 审计

而不是重新回到工具协议整理或 `protocol/schema` 暴露扩展。
