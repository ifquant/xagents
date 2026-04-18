## 背景

前一轮已经把 resumed status-check 做成了 runtime 级行为：像 `what next` 这类恢复后的提问，会直接走 worker/model path，不再误触发 planner routing，也不会顺手继续跑 unfinished queue。

但那时 replay 侧还有一个缺口：事件流里只能靠 `consumed_planner_round=false` 间接猜测“这是一轮非消耗型恢复回合”。这对机器和人都不够稳，因为：

- `consumed_planner_round=false` 只说明没花 planner budget，不说明它是不是 resumed continuation
- direct resume unfinished queue 和 resumed status-check 的心智模型不同，但 trace 上看起来还不够显式

这一提交就是把这层语义正式推进到协议和 trace。

## 主要目标

- 给 coordinator/planner 相关事件增加显式的 `non_consuming_resumed` 标记
- 让 trace node 能直接显示 `resume-observe` / `prepared-resume-observe`
- 保持旧 session 兼容，不因为新增字段把历史 JSONL 事件读坏

## 改动概览

- 在 `crates/core/src/lib.rs` 里扩展了三类事件：
  - `CoordinatorObservationRecorded`
  - `PlannerDecisionRecorded`
  - `CoordinatorPlanned`
- 新字段统一叫 `non_consuming_resumed`
- 这些字段都加了 `#[serde(default)]`，旧事件反序列化时默认回落到 `false`
- `runtime` 里把两类恢复路径写成显式协议：
  - resumed status-check
  - direct resume unfinished queue
- `session` 里新增 trace node kinds：
  - `ResumeObserve`
  - `PreparedResumeObserve`
- `cli trace` 也同步输出：
  - `resume-observe`
  - `prepared-resume-observe`

## 关键知识

### 1. “没有消耗 planner round” 和 “这是 resumed continuation” 不是一回事

这是这次最关键的建模点。

以前我们已经有 `consumed_planner_round`，它回答的是：

- 这次 decision 有没有真正通过 planner router，因而消耗 control-plane budget

但它回答不了：

- 这是不是一次从 session memory/恢复上下文延续出来的回合

举例：

- model follow-up directive 也可能不消耗 planner round
- 但它不一定是 resumed continuation

所以要单独加 `non_consuming_resumed`，而不是继续拿 `consumed_planner_round=false` 充当万能信号。

### 2. replay 语义要尽量少靠“组合推理”

如果某个重要语义需要同时看三个字段才能推出来，那它通常还不够稳定。

这次的目标就是把：

- resumed
- non-consuming
- observe/plan

这三个维度尽量直接落到 event 和 trace node 上，减少后续 query、审计、GUI、remote bridge 自己再拼装逻辑的负担。

## 补充知识

### 1. `#[serde(default)]` 是事件协议演进里非常常见的保守做法

给结构体或 enum variant 的新字段加 `#[serde(default)]`，旧 JSON 里没有这个字段时也能安全读出来。

这里默认值是 `false`，刚好符合我们对旧事件的保守解释：

- 旧事件没有显式写 `non_consuming_resumed`
- 那就不要擅自把它解释成恢复续跑

### 2. trace node kind 和事件字段不是同一层

事件字段解决的是“协议有没有表达力”。

trace node kind 解决的是“人一眼能不能读懂”。

这两层都要补：

- 只补字段，不补 node kind，CLI 还是难读
- 只补 node kind，不补字段，session/query/remote protocol 还是得靠二次推理

## 验证

本次实际跑过：

```bash
cargo test -p xagents-core --lib execution_event_round_trips -- --nocapture
cargo test -p xagents-session --lib planning_trace_nodes_expose_resume_queue_nodes -- --nocapture
cargo test -p xagents-session --lib planning_trace_nodes_expose_non_consuming_resumed_status_checks -- --nocapture
cargo test -p xagents-runtime --lib resumed_status_check_skips_planner_route_and_uses_context_summary -- --nocapture
cargo test -p xagents-runtime --lib what_next_status_check_does_not_resume_unfinished_queue_directly -- --nocapture
```

在提交前还会补跑：

```bash
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有新增 query filter 去直接筛 `non_consuming_resumed`
- 这次没有给 aggregate stats 增加专门的 resumed-status-check 计数
- 这次没有改 `brains`、`tools`、`protocol` 的主逻辑

