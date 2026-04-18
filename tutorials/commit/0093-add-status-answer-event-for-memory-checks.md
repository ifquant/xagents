## 背景

前一轮已经把 resumed status-check 收紧成：

- 不走 planner routing
- 不消耗 planner round
- 尽量直接从 `SessionMemoryPacket` 回答

但事件流里仍然有一个语义空洞：

- 这种“直接答复当前状态”的回合，最后还是落成普通 `MessageMerged`

这会让 replay 和 trace 看起来像一次常规 merge，而不是一次明确的 status answer。

## 主要目标

- 给 memory-based resumed status answer 一个明确事件类型
- 让 trace/replay 能直接区分“普通 merge”和“状态答复”
- 保持旧 session 和既有 node 语义兼容

## 改动概览

- `crates/core/src/lib.rs`
  - 新增 `StatusAnswerSource`
  - 新增 `ExecutionEvent::StatusAnswerRecorded`
- `crates/runtime/src/lib.rs`
  - resumed status-check 直接命中 memory path 时，落 `StatusAnswerRecorded`
  - 对应测试改成断言专用事件，而不是继续匹配 `MessageMerged`
- `crates/session/src/lib.rs`
  - trace summary 把这类事件记为 `status_answered`
  - trace node 里显示 `StatusAnswerRecorded`
- `README.md`
  - 同步说明 memory-based status answer 现在有专门事件

## 关键知识

### 1. “答复用户”不等于“合并结果”

`MessageMerged` 更像是：

- tool / brain / critic 的结果被 coordinator 合并回主链

而 resumed status-check 这类回合本质上是：

- runtime 根据 memory 直接生成一个当前状态答复

两者最后都可能表现成“输出了一段文本”，但控制语义不同。把它们继续压成一个事件，后面 replay 就只能猜。

### 2. 先把协议做对，再决定要不要扩 node kind

这次没有额外引入新的 trace node kind，而是先把底层事件类型独立出来。

这样做的好处是：

- runtime 先有稳定协议
- session/query/cli 可以逐步决定要不要把它渲染成新的 node

先分清事件，再分清展示层，比一上来改很多 trace 视图更稳。

## 补充知识

### `serde(default)` 兼容很重要

这类 execution event 扩展会直接影响旧 session 的回放。

所以这里的原则还是之前那条：

- 新语义尽量通过新增字段或新增变体表达
- 旧事件格式仍然能被现有 replay 正常读取

这样才能持续迭代 Claude Code 风格 runtime，而不是每次协议收紧都打断历史数据。

## 验证

本次实际跑过：

```bash
cargo test -p xagents-core --lib execution_event_round_trips -- --nocapture
cargo test -p xagents-session --lib planning_trace_nodes_expose_non_consuming_resumed_status_checks -- --nocapture
cargo test -p xagents-runtime --lib resumed_status_check_skips_planner_route_and_uses_context_summary -- --nocapture
cargo test -p xagents-runtime --lib what_next_status_check_does_not_resume_unfinished_queue_directly -- --nocapture
```

提交前还会补跑：

```bash
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有新增 `status-answer` 专属 trace node kind
- 这次没有把 `StatusAnswerRecorded` 继续推进到 query filter 维度
- 这次没有改 `brains`、`tools`、`protocol` 的主逻辑
