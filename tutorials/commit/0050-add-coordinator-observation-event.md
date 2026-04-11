# 0050: 把 observe 阶段也显式落成事件

这一步做的事情很小，但对 replay 很关键：把 coordinator 在 planning 之前真正“看到了什么”直接落成事件。

对应提交主题：

- `Core: add coordinator observation event`

## 上一步之后还差什么

前一步我们已经做了两件重要的事：

1. planner 输入统一成 `PlannerContextPacket`
2. packet 里的 observation 统一成 `PlannerObservation`

这已经让 `PlannerDecisionRecorded.request` 很有信息量了。

但还有一个小缺口：

- replay 想看 observe 阶段，需要先找到 planner decision
- 再从 decision 的 request packet 里反推 observe 输入

这虽然可行，但不够直接。

对于一个 agent runtime 来说，更自然的事件链应该是：

1. 我观察到了什么
2. 我基于这个观察做了什么决策

也就是：

- `observe`
- `plan`

两步都该显式落盘。

## 这次新增了什么事件

在 `crates/core/src/lib.rs` 里新增了：

```rust
ExecutionEvent::CoordinatorObservationRecorded {
    turn_index: u32,
    observation: PlannerObservation,
}
```

这条事件的意图很明确：

- 不重复记录整份 planner packet
- 只记录 coordinator 当前这一步的观察输入

因为 planner packet 里还会带：

- remaining budget
- timeout
- critic mode

那部分更像“planner 执行上下文”；而 `CoordinatorObservationRecorded` 想表达的是：

- 这一步 observe 阶段本身看到了什么

## runtime 里怎么接的

`crates/runtime/src/lib.rs` 里，`PlannedTurn::Coordinator` 分支现在会在调用 `plan_next_turn(...)` 之前，先做一次：

- `CoordinatorObservation` -> `PlannerObservation`
- `persist_event(CoordinatorObservationRecorded { ... })`

然后才继续原有的：

- `PlannerDecisionRecorded`
- `CoordinatorPlanned`

也就是说现在 coordinator 回合的显式链路变成了：

`TurnStarted -> CoordinatorObservationRecorded -> PlannerDecisionRecorded -> CoordinatorPlanned -> TurnCompleted`

如果没有 planner decision，也至少会留下：

`TurnStarted -> CoordinatorObservationRecorded -> TurnCompleted`

这条链对 replay 和 debug 更完整。

## 为什么不直接把 packet 整个再落一份

因为那会重复。

我们已经有：

- `PlannerDecisionRecorded.request` 记录完整 planner input packet

再加一条完整 packet 事件，会让事件流里出现两份高度重叠的信息。

更合适的分工是：

- `CoordinatorObservationRecorded`: 记录 observe 阶段的核心输入
- `PlannerDecisionRecorded`: 记录 planner 的完整输入和输出

这样两条事件互补，不是互相复制。

## 一个设计上的好处

有了这条事件以后，后面如果要做：

- observation-based replay
- planner quality diff
- “为什么 coordinator 在这里做这个决定”的调试界面

就不必总是依赖 planner decision 存在。

换句话说，哪怕某一步：

- planner 没产出 decision
- coordinator 只是收束

事件流里仍然会有：

- 它观察到了什么

这让“没做决定”的回合同样可审计。

## 这次测试补了什么

这次没有大改测试面，只补了一条很关键的断言：

- 在 `tool success -> replanning` 这条链路里，session 里必须出现 `CoordinatorObservationRecorded`
- 且 observation 要是 `PlannerObservation::ExternalResult`

这个断言的价值在于：

- 它证明 observe 事件真的进入了真实执行链
- 不是只在 core 里多了一个 enum variant

## 两个入门补充知识

### 1. “输入事件”和“决策事件”最好分开

很多系统喜欢只记录“最后决定了什么”，不记录“当时看到了什么”。

这样做的问题是，后面调试时你只能看到：

- 输出

看不到：

- 输入

而真正让人难排查的，往往正是输入阶段。

### 2. replay 可用性通常取决于事件的顺序颗粒度

如果事件链只有大块信息，replay 就只能粗粒度地“猜”。

如果事件链里把：

- observe
- plan
- execute

分开记录，replay 才会逐步变成真正的调试工具，而不是事后日志。

## 这次怎么验证

执行：

```bash
cargo fmt
cargo test
```

全部通过后，再提交这个 feature slice。
