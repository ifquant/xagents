## 背景

上一轮已经把 `status_answer_count` 接进了 runtime 的恢复策略：

- session memory 会累计 `StatusAnswerRecorded`
- runtime 会用这个计数判断某些模糊追问是不是还属于“连续问状态”

但这个信号还只是 runtime 内部知道：

- `PlannerContextPacket` 本身并没有显式字段
- planner/provider 如果想知道它，只能自己去翻 `memory_packet`

这会带来两个问题：

- protocol 不够清楚，语义被埋在 memory payload 里
- provider-side planner 行为不稳定，因为不同实现可能根本不会去解析 `memory_packet`

## 主要目标

- 把 `status_answer_count` 提升成 `PlannerContextPacket` 的显式字段
- 让 built-in planner 直接消费这个字段，而不是继续依赖隐式解析

## 改动概览

- `crates/core/src/lib.rs`
  - `PlannerContextPacket` 新增 `status_answer_count`
- `crates/runtime/src/lib.rs`
  - `planner_context_packet(...)` 会把 `memory_packet.status_answer_count` 提升到 packet 顶层
- `crates/brains/src/lib.rs`
  - built-in `NullBrainProvider::planner_route(...)` 会直接读取 `packet.status_answer_count`
  - 对 resumed input 且已有 status answer 历史的 `then what` / `what now` / `next?` 等模糊追问，planner 会显式返回：
    - `reason = planner preserved resumed status follow-up after prior status answers`
    - `payload.kind = resumed-status-follow-up`
- `README.md`
  - 同步说明这个字段已经进入 planner protocol

## 关键知识

### 1. 重要信号不要只藏在 memory payload 里

`memory_packet` 很适合装恢复态上下文，但不适合承担所有跨层控制语义。

如果一个字段会被：

- runtime 用来做策略判断
- planner/provider 用来做路由判断
- 后续 trace/audit 当作重要上下文理解

那它更适合提升成 packet 的显式字段，而不是继续深藏在某个嵌套结构里。

### 2. 显式字段比“约定解析 memory”更稳

如果继续要求 planner 去读 `memory_packet.status_answer_count`：

- provider 需要知道 memory 的内部结构
- packet 和 memory 的边界会越来越模糊
- 不同 planner 实现很容易行为漂移

把它提升到 `PlannerContextPacket` 顶层后，provider 只需要理解 planner protocol，不需要顺带理解 compaction memory 的全部内部设计。

## 补充知识

### 这是 protocol 收口，不是重复存储的坏味道

这里表面上看是重复：

- `memory_packet.status_answer_count`
- `PlannerContextPacket.status_answer_count`

但语义不一样：

- 前者是 resume memory 的持久化状态
- 后者是 planner 本轮决策时看到的显式输入

只要用途分层清楚，这种“把核心控制信号从底层 memory 提升到上层 packet”是值得的。

## 验证

本次实际跑过：

```bash
cargo test -p xagents-core --lib planner_context_packet_round_trips -- --nocapture
cargo test -p xagents-brains --lib planner_route_uses_explicit_status_answer_history_for_resumed_follow_up -- --nocapture
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有新增 `status_answer_count` 的独立 event 字段
- 这次没有让 control-plane budget 直接和 status answer history 联动
- 这次没有改 `session` query/aggregate 逻辑
