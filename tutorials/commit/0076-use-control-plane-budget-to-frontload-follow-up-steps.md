# 0076: 用 control-plane budget 前置 follow-up steps

这次提交把上一轮刚进入协议的 `control_plane_budget`，继续推进成了真正影响 planner 行为的输入。

一句话总结：

- 上一轮：planner 能看见还剩多少 rounds
- 这一轮：planner 会因为剩余 rounds 少，而提前多规划一步

## 为什么要做

前一轮我们把这些信息推进成了正式协议：

- `PlannerContextPacket.control_plane_budget`
- `CoordinatorObservationRecorded.control_plane_budget`
- `PlannerDecisionRecorded.control_plane_budget`

这解决了“可见性”问题，但还没解决“行为”问题。

如果 planner 看得见余额，却完全不根据余额改变行为，那它本质上还是：

- runtime 在外面硬性限流
- planner 自己只是旁观者

这和 Claude Code 风格的行为链路还差一层。  
真正更像 Claude Code 的地方在于：  
当系统知道“后面没几次规划机会了”，它会倾向于把后续收尾动作提前规划进当前 queue，而不是继续把希望押在下一轮 replanning 上。

所以这次的目标不是再加一个超时/预算字段，而是让 low-budget 情况下的 planner 开始改变 queue 形态。

## 这次改了什么

### 1. built-in planner 现在会识别 low planner budget

文件：

- `crates/brains/src/lib.rs`

`NullBrainProvider::planner_route(...)` 现在会先从 `PlannerContextPacket` 里读：

- `packet.observation`
- `packet.control_plane_budget.remaining_planner_rounds`

然后判断当前是否满足：

- 当前是 `InitialInput` 或 `ResumedInput`
- `remaining_planner_rounds <= 1`

满足时，如果请求又能明确路由到这些显式路径之一：

- `search`
- `fs:read`
- `fs:list`
- `knowledge`
- `action`

planner 就不再只给单步 artifact，而会直接生成一个两步 queue。

### 2. 两步 queue 的语义是“执行 + 收束”

这次新增的不是随便拼一个第二步，而是固定这类结构：

1. 第一条 step：显式执行 step
2. 第二条 step：`Model` merge / summarize step

例如：

- `look up workspace layout`

会在低 planner budget 下变成：

1. `knowledge:workspace layout`
2. `summarize the knowledge result and finish the task for request \`look up workspace layout\``

这里的重点不是文案本身，而是策略：

- 第一条 step 保证拿到结构化外部结果
- 第二条 step 直接把结果整理成最终输出

也就是说，planner 在最后一轮 planning 时，开始主动把“收尾动作”前置进 queue。

### 3. 为什么这一步必须写成 queue，而不是再做一次 follow-up replan

因为目标正好就是减少对后续 replanning 的依赖。

如果 low-budget 情况下仍然用：

- 先执行第一步
- 再希望第二轮 planner 补收尾

那和不改没有本质区别。

这次真正的变化是：

- 只剩最后一轮 planner budget 时
- planner 直接把后续 merge step 放进当前 `PlanningArtifact.queue`

这样 runtime 后面只是顺着 active queue 执行，不需要再额外消耗 planner round。

### 4. runtime 不需要新分支，现有 active queue 语义直接吃掉了这类 artifact

这也是这次实现比较干净的地方。

runtime 主体没有新增一个“special low-budget mode”。  
原因是之前几轮已经把 queue continuation 铺好了：

- `TaskQueueRecorded`
- `ActiveQueueState`
- `next_worker_turn_from_active_queue(...)`
- `TaskStepStarted / Completed / Failed`

所以这次只要 planner 开始产出两步 queue，runtime 就会自然按已有机制：

1. 跑第一步
2. 标记完成
3. 从 active queue 里拿下一步
4. 继续执行，不再回 planner

这说明前面几轮把 queue 先做成一等公民是值得的。  
现在一旦 planner 行为升级，不需要在 runtime 里再写一套旁路控制流。

## 这次踩到的一个实现坑

一开始我给第二个 `Model` step 生成的 prompt 是这种形式：

```text
summarize the knowledge result and finish the task: look up workspace layout
```

看起来没问题，但 runtime 里对 prompt path 的判断有一个旧约定：

- 只要 prompt `contains(':')`
- 又不是 `knowledge:` / `action:` 这类已知前缀
- 就会被当成 tool-like explicit prompt 处理

结果就是：

- planner 以为第二步是普通 model step
- runtime 却把它误看成显式执行前缀风格 prompt

这个 bug 很隐蔽，因为 queue 结构本身是对的，但 worker 执行语义会被旧的 prefix 规则污染。

最后修法很简单：

- 不在普通 model merge prompt 里放裸冒号

改成：

```text
summarize the knowledge result and finish the task for request `look up workspace layout`
```

这个坑值得记住：  
在 agent runtime 里，普通自然语言 prompt 也可能意外踩中协议分隔符。  
如果系统已经把 `:` 当成执行前缀语义，后面再生成自由文本时就要格外小心。

## 测试补了什么

### `brains` 层

新增了两个重点测试：

1. `planner_route_frontloads_knowledge_follow_up_when_planner_budget_is_low`
2. `planner_route_keeps_single_step_when_planner_budget_is_not_low`

这两个测试一起保证：

- 低 budget 时会真的生成两步 queue
- budget 不低时不会把所有请求都过度展开

也就是说，这次不是简单把 planner 改成“永远多做一步”，而是让它在 low-budget 情况下才变得更保守、更前置。

### `runtime` 层

新增：

1. `low_planner_budget_frontloads_follow_up_into_single_queue`

它验证的不是仅仅“planner 产出了两步 queue”，而是更关键的 runtime 结果：

- 整个 session 只产生一次 `PlannerDecisionRecorded`
- `TaskQueueRecorded` 里确实有两条 steps
- runtime 顺着 active queue 把两条 step 都消费掉

这说明 low-budget frontload 已经不只是 provider 里的局部 heuristic，而是能贯穿到真实 session 执行闭环。

## 验证方式

这次实际跑过：

```bash
cargo fmt
cargo test -p xagents-brains --lib planner_route_frontloads_knowledge_follow_up_when_planner_budget_is_low
cargo test -p xagents-brains --lib planner_route_keeps_single_step_when_planner_budget_is_not_low
cargo test -p xagents-runtime --lib low_planner_budget_frontloads_follow_up_into_single_queue
cargo test
```

## 这次故意没做什么

这次刻意没有继续扩：

- critic side 的 low-budget special strategy
- timeout / deny / failure observation 的 low-budget merge policy
- provider 侧更丰富的“剩余额度驱动 prompt 模板”
- control-plane budget 的事件级消耗 ledger

原因是这次先把最重要的一条主线跑通：

- planner 读 budget
- planner 改 queue
- runtime 无需额外旁路，直接执行

这条链稳定后，再往 `failure/timeout/critic` 分支扩，成本才会更低。

## 给新手的两个补充知识点

### 1. “看见状态” 和 “根据状态改变策略” 是两回事

很多系统做完 observability 之后，会误以为自己已经“支持了这个概念”。

其实不是。

例如这次：

- 上一轮只是把 control-plane budget 暴露出来
- 这一轮才是真正让 planner 因为 budget 变化而改变行为

所以做 agent runtime 时，最好经常问自己：

- 这个字段只是可观测？
- 还是已经真的参与决策？

### 2. 协议字符会反过来约束自由文本

如果系统里已经约定了：

- `knowledge:`
- `action:`
- `search:`
- `fs:read:`

这种前缀语义，

那之后生成“普通自然语言 prompt”时，就不能再假设冒号只是标点符号。  
因为 runtime 很可能会把它当成协议的一部分。

这次 frontloaded model step 踩的就是这个坑。
