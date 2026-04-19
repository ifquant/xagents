## 背景

前一轮已经把 `status_answer_count` 放进了 `PlannerContextPacket` 顶层，所以 planner 能知道一个 resumed session 里已经答过几次状态问题。

但 observe 阶段本身记录的是 `PlannerObservation`，不是完整 packet。这样一来，trace/replay 想看“这次恢复输入带着多少状态答复历史”，还得额外去反查 `memory_packet` 或完整 request JSON，协议层不够干净。

## 主要目标

把 `status_answer_count` 收进 `PlannerObservation::ResumedInput`，让恢复态观察本身就带上这条信息。

这样做有两个直接收益：

1. observe-stage replay 可以直接看懂这次恢复输入的状态历史。
2. built-in planner 不必再优先依赖 packet 顶层字段或 memory 反解析，读取路径更稳定。

## 改动概览

- 在 `crates/core/src/lib.rs` 里给 `PlannerObservation::ResumedInput` 新增了 `status_answer_count`，并用 `#[serde(default)]` 保持旧事件兼容。
- 在 `crates/runtime/src/lib.rs` 里，`CoordinatorObservation::ResumedInput` 同步携带这个字段；runtime 构造 resumed observation 时会直接从 `SessionMemoryPacket.status_answer_count` 回填。
- runtime 在把内部 `CoordinatorObservation` 转成公开的 `PlannerObservation` 时，也会把这个计数一起带出去。
- 在 `crates/brains/src/lib.rs` 里，built-in planner 现在优先读取 `PlannerObservation::ResumedInput.status_answer_count`，只在没有这类 observation 时才回退到 packet 顶层字段。
- 在 `crates/session/src/lib.rs` 里，trace summary 对 resumed observation 的描述现在会直接显示 `status_answers=...`。
- README 同步说明：恢复态的 status-answer 历史现在既在 packet 顶层可见，也在 resumed observation 本身可见。

## 关键知识

### `#[serde(default)]` 很适合给事件协议做增量演进

如果旧 JSON 里没有新字段，`serde` 会在反序列化时自动填默认值。像这次的 `status_answer_count: usize`，默认值就是 `0`。  
这能让旧事件日志继续可读，不需要一次性迁移所有历史数据。

### “顶层 packet 字段”和“observation 自身字段”不是重复设计

它们服务的读取场景不一样：

- `PlannerContextPacket.status_answer_count` 方便 planner/router 在统一入口直接取值。
- `PlannerObservation::ResumedInput.status_answer_count` 方便 observe-stage replay、trace、策略判断在只看 observation 时也能拿到同一条语义。

这类“同一事实在不同协议层都显式存在”的做法，适合那种需要既支持执行、又支持审计回放的 runtime。

## 补充知识

### 为什么这次还补了 legacy round-trip 测试

新增协议字段时，最容易漏掉的是“新代码能写，但旧事件读不回来”。  
所以这次在 `planner_context_packet_round_trips` 里额外加了一个旧版 resumed JSON 的反序列化断言，专门锁住：

- 老数据里没有 `PlannerObservation::ResumedInput.status_answer_count`
- 新代码仍然能把它安全读成 `0`

这类测试很便宜，但能有效防止回放兼容性被后续改动悄悄打破。

## 验证

执行了以下验证：

```bash
cargo test -p xagents-core --lib planner_context_packet_round_trips -- --nocapture
cargo test -p xagents-brains --lib planner_route_uses_explicit_status_answer_history_for_resumed_follow_up -- --nocapture
cargo test -p xagents-runtime --lib ambiguous_status_follow_up_without_history_still_uses_planner -- --nocapture
cargo test -p xagents-session --lib planning_trace_nodes_expose_non_consuming_resumed_status_checks -- --nocapture
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有新增专门的 `ExecutionEvent` 字段去单独记录 “resumed observation 的 status history 来源”，因为当前 observation 本身已经够表达。
- 这次也没有扩 `trace-search` 的筛选项；目前只是让 trace detail 和 planner protocol 先看得见这条语义。
