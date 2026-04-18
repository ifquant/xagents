# 0075: 把 control-plane budget 暴露进 planner 协议

本次提交把 `planner/critic` 的剩余预算从 runtime 内部状态推进成了可序列化、可回放、可审计的正式协议字段。

对应提交关注的是这条主线：

- planner 不只是“被限流”
- planner 还要“知道自己还剩多少额度”
- trace / replay 也要看得见这件事

## 为什么要做

上一轮我们已经给 profile 加了：

- `planner_timeout_secs`
- `critic_timeout_secs`
- `max_planner_rounds`
- `max_critic_reviews`

但那时这些限制仍然主要存在于 runtime 内部：

- `plan_next_turn(...)` 会读它们
- `route_request_with_policy(...)` 会消耗 planner rounds
- critic path 会检查 max reviews

问题是：

1. planner 自己看不到这组剩余额度
2. replay 看不到某次决策发生时控制面还剩多少预算
3. resume 虽然能延续计数，但上下文协议里没有把这件事显式说出来

这会让后续更难做：

- Claude Code 风格的 planner 自我收敛
- “快没 planner rounds 了，要不要保守一点”这类策略
- trace 审计时判断一条决策为什么没继续 replan

所以这次的核心目标不是“再加一个 runtime if”，而是把控制面预算推进成协议边界。

## 改了什么

### 1. 在 `core` 里新增 `ControlPlaneBudgetSnapshot`

文件：

- `crates/core/src/lib.rs`

新增类型：

- `ControlPlaneBudgetSnapshot`

字段：

- `remaining_planner_rounds`
- `remaining_critic_reviews`
- `planner_timeout_secs`
- `critic_timeout_secs`

这个结构的作用很明确：

- 它不是 policy 定义
- 它是某一时刻的预算快照

也就是：

- `ControlPlanePolicy` 负责定义上限
- `ControlPlaneBudgetSnapshot` 负责表达“当前还剩多少”

这是一个很常见、也很重要的分层方式。  
“配置”和值班中的“当前余额”不要混成一个结构，否则 replay 和实时状态很容易搅在一起。

### 2. `PlannerContextPacket` 现在会显式携带这份预算

过去 `PlannerContextPacket` 已经会告诉 planner：

- 当前 request 是什么
- 观察到的 observation 是什么
- 还剩多少 worker steps / tool calls

这次它继续扩成：

- `control_plane_budget`

这样 planner 收到 packet 时，不只能看 worker 平面的剩余额度，也能看 control plane 自己的余额。

这个变化的价值在于：  
以后就算换成真实模型 provider，planner 也可以直接把“还剩几轮规划”和“critic 还能审几次”作为推理输入，而不是依赖 runtime 在外面硬编码更多特殊分支。

### 3. `CoordinatorObservationRecorded` / `PlannerDecisionRecorded` 都带预算快照

这一步比 packet 本身更关键。

为什么？

因为 packet 只说明“planner 当时看到了什么”，  
但事件流要说明“系统当时处在什么预算状态”。

所以这次把 `control_plane_budget` 也挂到了：

- `ExecutionEvent::CoordinatorObservationRecorded`
- `ExecutionEvent::PlannerDecisionRecorded`

这样 trace 可以直接回答两个问题：

1. 进入 observe 阶段时控制面余额是多少
2. 真正做出这次 plan decision 时控制面余额是多少

这两者现在在实现里是同一轮的同一份 snapshot。  
这样做的好处是 replay 时不会出现“事件里一套、packet 里一套”的歧义。

### 4. runtime 不再只计算 budget，还会把它发出去

文件：

- `crates/runtime/src/lib.rs`

这里补了两个关键点：

1. `control_plane_budget_snapshot(...)`
2. `CoordinatorDecision.control_plane_budget`

为什么要加 `CoordinatorDecision.control_plane_budget`？

因为 planner round 在真正路由时会被消耗。  
如果不把“本轮 planning 前的快照”先固定下来，后面写事件时就会拿到已经变化过的计数，导致：

- packet 里是 planning 前的预算
- event 里变成 planning 后的预算

这会让 trace 很难解释。

所以当前做法是：

- 在 `plan_next_turn(...)` 开头先生成本轮 snapshot
- 把它挂到 `CoordinatorDecision`
- 后续 `CoordinatorObservationRecorded` 和 `PlannerDecisionRecorded` 都复用这份固定快照

这能保证同一轮 observe/plan 的预算语义一致。

### 5. `session` trace detail 现在会显示控制面余额

文件：

- `crates/session/src/lib.rs`

trace node summary 现在会附带：

- `planner_left=<n>`
- `critic_left=<n>`
- `planner_timeout=<secs>`
- `critic_timeout=<secs>`

这一步看起来只是 CLI 可读性增强，但对后续很重要。

因为现在 trace detail 已经不只是“事件名列表”，而是开始承担真正的 runtime 审计职责。  
如果控制面预算已经进入协议，却不进入 trace summary，那么它对日常调试仍然不够可用。

## 这次实现里一个容易忽略的点

`PermissionDenied` 这条分支也补到了新的 packet 构造参数。

这很重要，因为 deny-aware replanning 也是 planner 的一条正式控制路径。  
如果只改普通 planner path，不改 deny path，就会出现：

- 大多数决策有 control-plane budget
- permission deny 触发的 replanning 没有

这种“不完整的一致性”在 agent runtime 里很危险，后面调 trace 会非常难受。

## 验证方式

这次实际跑过：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test
```

结果全部通过。

## 没做什么

这次故意没做下面这些事：

- 没把 control-plane budget 单独做成新的 CLI 命令
- 没给 trace summary 增加更多聚合分析维度
- 没做“每次 planner/critic 消耗一格预算”的事件级 ledger
- 没把 provider 侧策略改成真正读取这组 budget 做复杂决策

原因很简单：

这一步的目标是先把协议打通。  
只有 packet、event、trace 都先看得见，后面再做更复杂的 control-plane 策略才不会继续依赖隐式 runtime 状态。

## 给新手的两个补充知识点

### 1. “配置” 和 “快照” 最好分开建模

很多系统一开始会把：

- 最大额度
- 当前剩余额度

都塞进一个结构里。

这样短期省事，但后面一做 replay、resume、审计、持久化，就很容易混乱。

这次这里拆成：

- `ControlPlanePolicy`
- `ControlPlaneBudgetSnapshot`

就是在提前避免这种问题。

### 2. 事件流一旦承担审计职责，就要避免同轮语义漂移

如果某个值会在一轮处理中被消耗或变化，最稳的做法通常是：

1. 先固定这轮的 snapshot
2. 再把这份 snapshot 往后传

而不是到处“重新现算一次”。

否则你最后会得到：

- packet 一份值
- event 一份值
- trace summary 又是一份值

然后三边对不上。

这类问题在 agent runtime 里特别常见，因为一次 turn 往往会跨很多层。
