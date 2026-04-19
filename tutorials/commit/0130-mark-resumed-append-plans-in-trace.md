## 背景

上一轮已经把 `ResumedResumeConfirmationFollowUp` 的 frontloaded queue action 从 `Replace` 改成了 `Append`。

这解决了行为层的问题：

- continuation-preserving 分支不再覆盖旧 queue
- 它会把确认式收尾接回现有上下文

但 trace / replay 还有一个残留问题：

- `Append` 本身并不稀奇
- delegation merge、普通 model follow-up 也可能用 `Append`

所以如果只在事件里看到：

- `TaskQueueRecorded { queue_update_action: Append }`

你还不知道它到底是：

- 普通 append merge
- 还是 resumed confirmation 的 continuation-specific append

## 主要目标

把这类 `Append` 型 resumed confirmation 从普通 append 里显式区分出来：

1. `TaskQueueRecorded` 显式带上 resumed-confirmation 的 typed metadata
2. session trace 为它新增单独的 node kind
3. CLI 用单独标签展示它

## 改动概览

- 在 `crates/core/src/lib.rs` 中：
  - `ExecutionEvent::TaskQueueRecorded` 新增：
    - `resume_confirmation_source: Option<ResumeConfirmationSource>`
    - `plan_control_kind: Option<PlanControlKind>`
  - 两个字段都加了 `#[serde(default)]`，旧事件仍可兼容读取
- 在 `crates/runtime/src/lib.rs` 中：
  - runtime 在记录 `TaskQueueRecorded` 时，会从 `planning_artifact.decision.control` 回填：
    - `resume_confirmation_source`
    - `plan_control_kind`
- 在 `crates/session/src/lib.rs` 中：
  - 新增 `PlanningTraceNodeKind::ResumeAppendPlan`
  - 如果 `TaskQueueRecorded` 是：
    - `queue_update_action = Append`
    - 且 `plan_control_kind` 属于 resumed confirmation 路径
  - 就不再显示成普通 `plan`，而是显示成 `resume-append-plan`
  - summary 里也会直接吸收这组 event-level typed metadata
- 在 `crates/cli/src/main.rs` 中：
  - 新增 `resume-append-plan` 标签
- 测试中：
  - 新增 `planning_trace_nodes_expose_resumed_append_queue_nodes`
  - 并补齐所有显式 `TaskQueueRecorded` 构造点的新字段

## 关键知识

### 1. 行为已经分化，不代表 trace 就自动分化

很多系统里常见的错觉是：

- runtime 行为已经不同了
- 所以 trace 自然也会“看起来不同”

其实不一定。

如果事件协议还是只给你：

- `Append`

那 replay 层仍然得自己猜它是哪一类 append。行为分化不会自动变成可读协议，必须显式落字段。

### 2. `TaskQueueRecorded` 才是这类区别最合适的落点

这次没有新建额外事件，而是把 metadata 收到：

- `TaskQueueRecorded`

因为问题的本质就是：

- 同样是 queue 更新事件
- 其中一类 append 带有 resumed confirmation 的特殊语义

把差异直接贴在 queue update 事件上，比再引一个平行事件更稳，也更兼容现有 replay 逻辑。

## 补充知识

### 1. 为什么还要在 trace node 层再做一个 `resume-append-plan`

只加字段还不够，因为人看 trace 列表时首先看到的是 node kind。

如果 node kind 仍然只是：

- `plan`

那你仍然要点开 summary 才知道它其实是 resumed append。增加单独 node kind，等于把这个 distinction 提升成第一眼可见的信息。

### 2. 这类协议字段一定要 `serde(default)`

`TaskQueueRecorded` 是历史事件流的一部分。

一旦直接新增字段却不加默认值，旧 session log 在反序列化时就可能炸掉。这里保留：

- `#[serde(default)]`

是为了让：

- 新代码可以读旧事件
- 新事件也能带更细的 typed metadata

这是事件协议演进里最值钱的基本功。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-session --lib
cargo test -p xagents-runtime --lib
cargo test
```

重点验证：

- `TaskQueueRecorded` 新字段不会破坏现有编译和回放
- resumed append queue 会被 trace 渲染成 `resume-append-plan`
- runtime 记录事件时确实带上了 typed control metadata

## 未覆盖项

- 这次没有新增新的 query filter / group-by 维度
- 也没有继续调整 planner 的 stop/append/replace 策略
- 当前目标只是把已经存在的 resumed append 行为，提升成事件和 trace 中的一等语义
