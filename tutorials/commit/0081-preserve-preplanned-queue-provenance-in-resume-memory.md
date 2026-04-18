# 0081: 在 resume memory 里保留 preplanned queue 来源

这次提交补的不是新的 planner 行为，而是把上一轮已经进入 trace 的 `preplanned coordinator` 语义继续推进到 `resume / compaction`。

一句话说：

- 之前：session memory 知道当前还有一条 `active_queue`，也知道它的 `trace_id` 和 `queue_update_action`
- 现在：session memory 还会知道这条 queue 是不是来自 `PreparedCoordinator`

也就是新增了一个很小但关键的字段：

- `SessionMemoryPacket.active_queue_preplanned`

## 为什么要做

上一轮我们已经把 prepared coordinator 暴露进了事件流和 trace：

- `CoordinatorObservationRecorded`
- `PlannerDecisionRecorded`
- `TaskQueueRecorded`
- `CoordinatorPlanned`

这些事件都已经带了 `preplanned: bool`。

但 resume 这条线还有一个缺口：

- compaction 生成 `SessionMemoryPacket` 时，只会记住 active queue 的内容
- resumed session 看到的是“有一条 queue 可以继续”
- 却看不见“这条 queue 本来是普通 planning 产物，还是 control-path 的 preplanned continuation”

这会让 resumed context 丢掉一个真实运行时事实：

- 当前未完成工作到底是正常的 planner queue
  还是
- 一次已经提前算好的 control-path continuation

如果这个事实在 memory 里丢了，后面无论是 direct resume，还是 resumed planner prompt，看到的都是一份降级后的 queue snapshot。

## 这次改了什么

### 1. `SessionMemoryPacket` 新增 `active_queue_preplanned`

文件：

- `crates/core/src/lib.rs`

这次给 `SessionMemoryPacket` 增加了：

- `active_queue_preplanned: Option<bool>`

继续保留 `#[serde(default)]`，这样旧 compaction 文件没有这个字段时也能正常反序列化。

这一步很关键，因为 resume memory 是持久化边界，不是只在 runtime 里多放一个临时变量就够了。

### 2. runtime 从 `TaskQueueRecorded` 回放 queue provenance

文件：

- `crates/runtime/src/lib.rs`

`session_memory_packet(...)` 现在在扫描事件流时，会把最近一条 active queue 对应的：

- `trace_id`
- `queue_update_action`
- `preplanned`

一起提取出来。

也就是说，queue provenance 现在来自 runtime 的 source event，而不是 session 层后推。

这是更稳的做法，因为真正知道 queue 是不是 prepared 的，是写出 `TaskQueueRecorded { preplanned, .. }` 的 runtime。

### 3. direct resume unfinished queue 时，把 provenance 带回 planning artifact

文件：

- `crates/runtime/src/lib.rs`

`planning_artifact_from_memory(...)` 在构造 resumed planning artifact 时，现在会把：

- `active_queue_preplanned`

也写进 decision payload。

这不是为了“多记一个字段”，而是为了让 direct resume 这条路径不再把 queue 恢复成一个无来源的普通 artifact。

### 4. resumed planner prompt 显式显示 queue provenance

文件：

- `crates/session/src/lib.rs`

`active_queue_memory` 摘要现在会输出：

- `trace_id`
- `preplanned`
- `action`
- `goal`
- `steps`

这样 resumed planner prompt 不再只看见：

- 这是哪条 queue
- 这条 queue 有几步

还会看见：

- 这条 queue 是否来自 preplanned coordinator continuation

## 这次新增了什么测试

主要补了两类测试。

### 1. 普通 queue-aware memory 继续保留 `preplanned=false`

文件：

- `crates/runtime/src/lib.rs`

已有测试：

- `resume_context_carries_queue_aware_memory_packet`

现在额外断言：

- `active_queue_preplanned == Some(false)`
- resumed planner prompt 里包含 `preplanned=Some(false)`

这保证新字段不会把普通 queue 都误标成 prepared。

### 2. control-path preplanned queue 能进入 resume memory

文件：

- `crates/runtime/src/lib.rs`

新增测试：

- `resume_context_carries_preplanned_queue_provenance`

这条测试走的是 low-budget permission-denied recovery 路径。它验证：

- resume context 里的 `SessionMemoryPacket.active_queue_preplanned == Some(true)`
- planner prompt 里也能看到 `preplanned=Some(true)`

也就是说，prepared queue 的 provenance 已经真正穿过：

- runtime events
- compaction memory
- resumed context

而不是只停留在 trace。

## 这次刻意没做什么

这次没有继续做：

- 根据 `active_queue_preplanned` 改 resume policy
- 把 preplanned provenance 再单独做成新的 trace summary 统计
- 新增更复杂的 queue origin enum

原因是这一轮先补“事实不丢失”。

只有 provenance 先稳稳进入 `SessionMemoryPacket`，后面才值得讨论：

- resume policy 是否要因此分流
- planner 是否要对 prepared queue 和普通 queue 做不同策略

## 验证方式

这次实际跑过：

```bash
cargo test -p xagents-core --lib planner_context_packet_round_trips
cargo test -p xagents-runtime --lib resume_context_carries_queue_aware_memory_packet
cargo test -p xagents-runtime --lib resume_context_carries_preplanned_queue_provenance
cargo test
```

## 给新手的两个补充知识点

### 1. “能恢复内容”不等于“能恢复来源”

很多系统在做 resume 时，只关注：

- 还有哪些任务没做完
- 上次输出了什么

但真正影响后续策略的，往往还包括“这些状态是怎么来的”。

这次的 `active_queue_preplanned` 就属于来源信息。  
如果只恢复 queue 内容，不恢复 queue 来源，系统在 resumed 场景里就会更像“硬拼出来的一份状态快照”，而不是原运行时的连续体。

### 2. `serde(default)` 是做持久化协议演进时很常见的低风险手段

给持久化结构加字段时，一个常见风险是旧文件反序列化直接失败。

像这次这样给新增字段加：

```rust
#[serde(default)]
```

好处是：

- 新代码可以读旧数据
- 旧 compaction 文件不用立刻迁移
- 可以先把协议平滑扩大，再决定要不要做专门的升级工具

这对 event log / snapshot / compaction 这类长期演进的数据格式尤其重要。
