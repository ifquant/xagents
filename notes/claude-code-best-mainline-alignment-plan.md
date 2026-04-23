# `xagents` 对齐 `claude-code-best` 主线执行计划

## 目的

这份文档不是再判断“是否偏线”，而是把已经完成的主线重审结论，进一步落成下一阶段可直接执行的对齐计划。

它服务于两个目标：

- 给后续实现轮一个稳定的主线优先级
- 给未来的并发拆分提供一个不会再漂到 `protocol/schema` 支线上的执行依据

本计划默认不回滚既有 `protocol` 收口，不做大范围路线重排，也不把 CLI 表层兼容当成当前阶段目标。

## 当前判断基线

`xagents` 当前要继续对齐的主线，固定只看四条：

1. turn / query loop 的执行组织
2. tool orchestration 是否完整进入事件流
3. session / resume 是否已经是一等 runtime 能力
4. compaction 是否真正进入行为链，而不只是 persistence/schema

## 仓内主链现状

### 1. Query / Turn 主链已经有骨架，但仍缺一次专门的行为审计

从现有代码可以确认，主链相关类型和入口已经存在：

- `core`
  - `TaskQueue`
  - `PlanningArtifact`
  - `ExecutionEvent::TaskQueueRecorded`
- `runtime`
  - `AgentRuntime`
  - planner artifact 路由与 queue update action
  - `continue` / `resume` 相关 request heuristic
- `session`
  - `resume(...)`
  - `SessionRecord`
  - `latest_compaction`
  - `active_events`
- `brains`
  - built-in planner route
  - `PlanningArtifact` 构造与 typed control 路由

这说明主链不是空白。

但仓内目前还缺一份明确回答以下问题的行为文档：

- `run -> planner/coordinator -> queue -> worker/tool -> merge -> persist -> continue/resume` 这条链是否真的统一
- 哪些路径仍然靠局部 heuristic 硬拐，而不是统一 runtime 主链
- `continue` / `resume` 到底是 runtime 主能力，还是“CLI 入口 + 恢复后继续猜”

### 2. Tool orchestration 的事件模型已经很强，但完整性还没被正式审计

从 `core` 可以直接看到 execution event 已经覆盖：

- `ToolCallRequested`
- `ToolCallApproved`
- `ToolCallDenied`
- `ToolCallStarted`
- `ToolCallStdoutChunk`
- `ToolCallCompleted`
- `ToolCallFailed`

从 `runtime` / `session` 可以看到：

- runtime 内部已经消费 `ToolCall` / `ToolResult`
- replay / trace summary 也已经能够恢复至少一部分工具语义

这说明“工具进入事件流”已经不是假设，而是现有能力。

但当前还缺少一份正式审计，回答：

- 所有工具路径是否都经过统一 execution event，而不是存在 helper 旁路
- runtime 是否始终消费结构化 `ToolResult`
- replay / trace summary 是否会丢掉某些关键工具行为语义

### 3. Session / Resume 已经是一等能力，但要重新确认它在 query 主链中的地位

从现有实现可确认：

- `resume(...)` 已是 `session` 主能力
- `resume_context` 已进入 `runtime`
- `SessionMemoryPacket` 已在主链里使用
- legacy replay / compatibility 覆盖非常多

问题已经不再是“有没有 session/resume”，而是：

- 这些能力在 runtime/query 主链里是否已站稳第一层地位
- 还是仍有一部分恢复后的行为，只是依赖后续 heuristic 补洞

这也是下一阶段最值得检查的点之一。

### 4. Compaction 当前更像 persistence + compatibility 强项，行为边界仍未正式收口

从 `runtime` 可以看到：

- 已有 `CompactionHook`
- 已有默认实现和 hook 位

从 `session` 可以看到：

- 已有 compaction 读写
- 已有 latest compaction 恢复
- 已有大量 legacy compaction compatibility 覆盖

这说明 compaction 在持久化和兼容性层面已经很扎实。

但当前还没有正式回答：

- compact 触发点是否已经被 runtime 当作 query 行为边界对待
- compact 结果是否真的稳定影响 resumed context / planner prompt rebuild
- `memory_packet` 当前到底是主行为输入，还是更多只是 replay/compatibility 附带结构

因此 compaction 是最可能出现“仓库里看起来做了很多，但主线意义上还没收口”的一条线。

## 对齐执行顺序

下一阶段固定按三包推进，不再按最近 commit 惯性从 `protocol` 继续向下挖。

### 包 1：Query / Turn 主循环对齐审计

#### 目标

给出一份能直接指导后续实现的行为图，明确：

- 当前 query loop 的真实入口和统一主链
- `continue` / `resume` 是否已经成为 runtime first-class behavior
- planner / worker / merge / persist 是否存在绕开事件流的捷径

#### 主要观察面

- `crates/runtime/src/lib.rs`
- `crates/brains/src/lib.rs`
- `crates/session/src/lib.rs`
- 必要时回看 `notes/claude-code-best-breakdown.md`

#### 期望输出

- 一张按行为节点组织的 query loop 说明
- 已对齐节点
- 缺口节点
- 当前最大缺口属于：
  - 行为节点缺失
  - 状态边界不清
  - replay 一致性不足

#### 完成标准

读完文档的人，不需要自己再猜：

- 主循环到底从哪里进入
- `continue/resume` 在哪里接回主链
- 哪些路径已经统一，哪些还只是局部 heuristic

### 包 2：Tool orchestration 事件流完整性审计

#### 目标

确认工具系统已经在哪些地方真正是 runtime 主链的一部分，以及哪些地方仍然只是“有事件类型，但还没形成统一行为闭环”。

#### 主要观察面

- `crates/core/src/lib.rs` 中的 `ToolCall` / `ToolResult` / `ExecutionEvent`
- `crates/runtime/src/lib.rs` 中的 tool 执行路径
- `crates/session/src/lib.rs` 中 replay / trace summary 对 tool 事件的恢复

#### 输出分类

必须把当前能力分成三类：

1. 已完整进入主链
2. 已有事件，但 replay/merge 语义仍不完整
3. 仍停留在 helper 或局部路径，尚未成为统一主链的一部分

#### 完成标准

后续实现轮可以直接拿这份分类，决定：

- 哪些工具行为该先补 runtime 统一路径
- 哪些只需要补 replay / trace / merge 恢复
- 哪些不该先动，因为已经完整进入主链

### 包 3：Compaction 行为边界差距审计

#### 目标

把 compaction 从“已经有很多代码”拆成更准确的主线判断：

- 仅持久化能力
- persistence + compatibility 能力
- 已进入 query/runtime 行为边界

#### 主要观察面

- `crates/runtime/src/lib.rs` 的 `CompactionHook`
- `crates/session/src/lib.rs` 的 compaction 读写与 `resume(...)`
- `resume_context` 与 planner prompt rebuild 的消费路径

#### 必答问题

- 触发点是否属于 runtime 主链
- compact 结果是否真正影响 resumed context
- compact 结果是否真正影响 planner prompt rebuild
- `memory_packet` 当前更像行为输入，还是兼容性附带结构

#### 完成标准

审计结束后必须能明确下一轮实现应该优先补哪类东西：

- 行为消费点
- 触发策略
- 摘要策略

不能再继续笼统地说“compaction 还要继续完善”。

## 现有 resumed-confirmation / stop-aware 线的重新归类规则

这条线本身不暂停，但必须按“是否直接影响 runtime 行为”重新归类。

### 保留为主线延伸的部分

- direct resume vs planner fallback
- queue update action 的 typed 决策
- frontload `Stop` / `Append` / `Replace` 的行为分化
- replay 是否能无歧义恢复这些行为

### 降为支线的部分

- 只影响 query/group-by/aggregate 的分析维度
- 只影响 schema/CLI/README 可见性的补充暴露
- 不再改变 runtime 主行为，只是让既有行为更容易查询的工作

## `protocol/schema` 线的冻结规则

从本计划开始，`protocol/schema` 线进入被动配套状态。

### 允许继续动它的前提

只有两种情况：

1. 主线行为新增了新的 first-class contract，需要同步导出
2. 主线行为已经落地，但缺少最小必要的 CLI / schema / README 可见性

### 明确暂停的工作类型

- protocol-only helper 清理
- protocol-only registry/shape/entry 表达式重构
- 不改变 runtime 行为的 protocol 测试瘦身

### 执行约束

后续任何实现计划默认不得把：

- `crates/protocol`
- `crates/cli`

作为第一落点，除非已经先完成主线行为定义。

## 建议的下一阶段前三个实现主题

这三个主题按顺序恢复推进。

### 1. Query / Turn 主循环缺口收口

先完成包 1 审计，再从审计输出中选择最靠近主链中心的一个缺口进入实现。

优先级最高，因为它决定后续所有 resumed / tool / compact 都是在统一主链上演进，还是继续在局部 heuristic 上叠补丁。

### 2. Tool orchestration 统一行为闭环

在确认主循环边界之后，优先补那些：

- 仍未完整进入 execution event 主链
- 或 replay / merge 恢复还不够稳定

的工具行为点。

### 3. Compaction 的行为消费点

只有在 query loop 和 tool orchestration 的主链边界更清楚后，才进入 compaction 的行为消费点收口。

这样可以避免 compaction 在行为链定义尚不清晰时，继续只长在 persistence/compatibility 一侧。

## 后续并发拆分建议

如果下一轮要并发，不按 crate 平均拆，而按主线三包拆：

- Query / turn loop
- Tool orchestration
- Compaction / resume 行为边界

`protocol/cli` 只做被动配套，不单独占一个主包。

原因很简单：

- 当前 drift 就是因为下游配套层获得了过高优先级
- 如果继续给 `protocol/cli` 独立主包，容易再次偏离 `claude-code-best` 主线

## 使用方法

这份文档不是归档说明，而是执行起点。

后续任何“继续推进”都应先回答：

- 这次推进属于三条主线包中的哪一包
- 它改变的是 runtime 行为，还是只是分析/协议可见性
- 如果是后者，为什么它没有先被降级为被动配套

只有先回答清楚，再继续实现，才能避免再次漂回下游清理惯性。
