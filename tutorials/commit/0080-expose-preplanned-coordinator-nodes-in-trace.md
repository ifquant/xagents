# 0080: 在 trace 里显式展示 preplanned coordinator 节点

这次提交不是再改 planner 行为，而是把上一轮 runtime 新引入的 `PreparedCoordinator` 真正暴露到协议和 trace 层。

一句话说，就是：

- 之前：runtime 内部已经有了 prepared coordinator，但事件流和 trace 看起来仍像普通 coordinator
- 现在：事件本身就会标明 `preplanned`，trace node 也会显示 `prepared-observe` / `prepared-plan`

## 为什么要做

上一轮我们已经修了一个很关键的 runtime 问题：

- control observation 不再被双重 planning
- worker/critic 分支第一次算出来的 `CoordinatorDecision` 会被带进一个 prepared coordinator turn

这解决了行为问题，但还留下一个可观测性问题：

- replay 看到的还是普通 `CoordinatorObservationRecorded`
- `PlannerDecisionRecorded`
- `TaskQueueRecorded`
- `CoordinatorPlanned`

也就是说，虽然底层已经不是“现场 planning”，而是“拿着上轮算好的 decision 进入 coordinator turn”，但 trace 层完全看不出来。

这会让后面几个方向都变差：

- 调试 runtime 时，很难区分这是“当场 plan”还是“延迟落盘的 preplanned decision”
- replay 看起来像 coordinator 又重新 plan 了一次
- 后续如果要做 remote protocol 或更细的 trace 可视化，就没有正式字段可依赖，只能靠猜

所以这次要补的不是 UI 文案，而是正式协议。

## 这次改了什么

### 1. 给核心 planning 事件补 `preplanned` 字段

文件：

- `crates/core/src/lib.rs`

这次把 `preplanned: bool` 加进了四类核心事件：

- `CoordinatorObservationRecorded`
- `PlannerDecisionRecorded`
- `TaskQueueRecorded`
- `CoordinatorPlanned`

为什么是这四个？

因为上一轮的 prepared coordinator 不是只影响某一个事件，而是影响整条 planning 小链：

1. coordinator 观察到了什么
2. planner 决定了什么
3. queue 怎样被记录
4. coordinator 最终派发了什么

如果只给其中一个事件加标记，trace 还是会断开。  
把这四个事件统一打上 `preplanned`，事件流才真正表达出：

- 这是一次普通 coordinator planning
  还是
- 这是一次“先前已经算好，现在进入 coordinator turn 落盘与派发”的 prepared planning

### 2. runtime 在普通/prepared coordinator turn 之间显式区分

文件：

- `crates/runtime/src/lib.rs`

这次没有改新的 planner 规则，而是把 event 打标做对：

- 普通 `PlannedTurn::Coordinator` 发出的 planning 事件：`preplanned = false`
- `PlannedTurn::PreparedCoordinator` 发出的 planning 事件：`preplanned = true`

这样 trace 看见的不是“猜出来的 prepared”，而是 runtime 亲自写下来的 prepared。

也就是说，这次不是在 session 层推断，而是在 runtime source of truth 里声明。

### 3. session trace node 新增 `PreparedObserve` / `PreparedPlan`

文件：

- `crates/session/src/lib.rs`

这次在 trace node kind 里新增了两个显式节点类型：

- `PreparedObserve`
- `PreparedPlan`

然后把事件映射改成：

- `CoordinatorObservationRecorded(preplanned=false)` -> `Observe`
- `CoordinatorObservationRecorded(preplanned=true)` -> `PreparedObserve`
- `PlannerDecisionRecorded / TaskQueueRecorded / CoordinatorPlanned` 对应的 `preplanned=true` -> `PreparedPlan`

这样做有一个很实际的好处：

- trace node 的“阶段语义”继续保留
- 但 prepared planning 不再被折叠进普通 `plan`

所以现在一条 trace 可以直接看出：

- 哪些是正常 observe / plan
- 哪些是上一轮先算好、这一轮才落盘的 prepared coordinator 节点

### 4. CLI 也同步显示 `prepared-observe` / `prepared-plan`

文件：

- `crates/cli/src/main.rs`

这次 `xagents trace <session> <trace>` 的 node kind 映射也同步了：

- `prepared-observe`
- `prepared-plan`

这很重要，因为如果 session 层已经分了新 kind，但 CLI 还是都打印成 `plan`，用户还是看不出区别。

## 这次新增了什么测试

核心新增测试在：

- `crates/session/src/lib.rs`

新加：

- `planning_trace_nodes_expose_preplanned_coordinator_nodes`

这个测试直接构造了一条带 `preplanned=true` 的 trace 事件流，验证：

- `CoordinatorObservationRecorded` 会变成 `PreparedObserve`
- `PlannerDecisionRecorded` 会变成 `PreparedPlan`
- `CoordinatorPlanned` 会变成 `PreparedPlan`

这条测试的意义不是“多一条 fixture”，而是把这次新增的 trace 语义固定住。  
以后如果有人又把 prepared node 折回普通 `plan`，这条测试会直接红。

## 这次刻意没做什么

这次没有继续做：

- 更复杂的 trace 图形化展示
- 新的 replay UI
- 新的 planner 行为调整
- remote protocol 对 prepared node 的单独 endpoint

原因很简单：

- 现在最重要的是先让底层协议和 trace 语义一致

如果协议层还没区分 prepared，先做更多展示只会把猜测硬编码到上层。

## 验证方式

这次实际跑过：

```bash
cargo test -p xagents-session --lib planning_trace_nodes_expose_preplanned_coordinator_nodes
cargo test -p xagents-session --lib planning_trace_nodes_expose_observe_plan_execute_merge_sequence
cargo test -p xagents-core --lib
cargo test
```

## 给新手的两个补充知识点

### 1. 可观测性最好来自源协议，不要来自展示层猜测

很多系统一开始会图快，直接在展示层推断：

- “看起来像 prepared”
- “这个事件大概是延迟落盘的”

这种做法短期能跑，长期很危险，因为：

- runtime 真行为一变，推断就失真
- 不同消费者会猜出不同语义

更稳的做法是像这次一样：

- 先让 source event 明确携带 `preplanned`
- 再让 session / CLI 只是消费这个事实

### 2. node kind 的新增不只是前端标签，而是调试粒度升级

表面看：

- `plan`
- `prepared-plan`

只差一个前缀。

但对调试来说，它们代表的问题完全不同：

- `plan`: 当场发生的 planner 决策
- `prepared-plan`: 之前已经算好，这一轮只是落盘与派发

如果这两种状态不分开，你在追“为什么 planner budget 被吃掉”或者“为什么 trace 看起来像重复 planning”时，会非常难定位。
