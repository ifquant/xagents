# 0079: 避免 control observations 被重复 planning

这次提交修的不是新的 planner 规则，而是 runtime 怎样真正把已有规则执行到位。

一句话说，就是：

- 之前：某些 control observation 会先被 runtime 偷跑一次 planner probe，然后下一轮 coordinator turn 再真跑一次 planning
- 现在：同一个 observation 只会真正 planning 一次，而且 low-budget frontloaded queue 会继续把后续 step 跑完

## 为什么要做

前两轮已经把两块基础打好了：

1. low-budget 时，planner 会把 control-path recovery 前置成两步 `Model` queue
2. 空的 explicit-prefix probe 不再消耗 planner round

但 runtime 里还留着一个更隐蔽的问题：

- worker/critic 某些分支为了判断“要不要继续”
- 会先调用一次 `plan_next_turn(...)`
- 如果返回 `Some(...)`，只是把原始 `CoordinatorTurn` 排回队列
- 下一轮 coordinator turn 开始时，又会重新调一次 `plan_next_turn(...)`

这就造成了同一个 control observation 的双重 planning。

在普通预算下，这更像“浪费一次 planner round”。  
在低 budget 下，这会直接破坏行为：

- `permission denied`
- `timeout`
- `delegation completed`

这些路径刚好都可能只剩最后一轮 planner budget。  
第一下 probe 已经把预算吃掉了，第二下真正 coordinator turn 再来时，planner 就可能已经没预算了。

结果就是：

- planner event 流不完整
- low-budget frontloaded queue 触发不稳定
- trace 看起来像“应该恢复，但没真正接上”

## 这次改了什么

### 1. 增加 `PreparedCoordinator` turn，避免同一 observation 重复 planning

文件：

- `crates/runtime/src/lib.rs`

这次新增了一个新的 turn 形态：

- `PlannedTurn::PreparedCoordinator`

它的作用很直接：

- worker/critic 分支第一次算出 `CoordinatorDecision` 后
- 不再只把裸 `CoordinatorTurn` 排回队列
- 而是把“observation + 已经算好的 decision”一起排成一个 prepared coordinator turn

这样下一轮进入 coordinator 时：

- 仍然有独立的 `TurnStarted`
- 仍然会落 `CoordinatorObservationRecorded`
- 仍然会落 `PlannerDecisionRecorded` / `TaskQueueRecorded` / `CoordinatorPlanned`

但不会再对同一个 observation 重新调第二次 planner。

这是这次最重要的结构变化。

### 2. 把多处“先 probe 再排回 coordinator”改成统一的 preplanned 路径

新增 helper：

- `preplan_coordinator_turn(...)`
- `persist_coordinator_decision(...)`

它们把原本分散在很多分支里的逻辑收了起来。

这次覆盖了这些容易双重 planning 的路径：

- `CriticReviewCompleted`
- `BrainSuccess`
- `DelegationCompleted`
- `brain timeout`
- `brain/tool failure`
- `tool success`
- `tool timeout`
- `permission denied`

其中 `permission denied` 之前甚至根本没进入 `CoordinatorObservation` 协议，而是直接在 deny 分支里手工 route 一次。  
这次顺手把它拉回统一控制面，新增：

- `CoordinatorObservation::PermissionDenied`

这样 deny / timeout / failure / delegation 都开始用同一种 coordinator planning contract。

### 3. frontloaded control `Model` step 没有 directive 时，现在会继续 active queue

这是这次修到的另一个关键 runtime bug。

之前在 worker 成功分支里，如果当前 step 是：

- `WorkerExecution::Model`
- 且 prompt 是 `external_result_follow_up`

runtime 会优先看有没有 `ModelFollowUpDirective`。

问题是：

- 如果没有 directive
- 逻辑就停在那里了
- 它不会再回到 `queue_follow_up_turn(...)`

这对普通单步 model follow-up 也许没那么明显，  
但对 low-budget frontloaded control queue 来说是致命的，因为：

1. 第一步就是一个带 packet JSON 的 `Model` step
2. 第二步才是真正的“finish recovery” step
3. 如果第一步结束后不继续 active queue
4. 整个 frontloaded queue 就只跑了一半

这次改成：

- 有 directive：继续走 directive
- 没 directive：回落到 `queue_follow_up_turn(...)`

这样 frontloaded control queue 才真的能把第二步跑完。

### 4. delegation 的 low-budget frontloaded merge 现在保留 `Append` 语义

文件：

- `crates/brains/src/lib.rs`

这次还修了一个 delegation 语义细节。

之前 `serialize_frontloaded_control_follow_up_artifact(...)` 里把：

- `queue_update_action`

写死成了 `"Replace"`。

这对 `permission denied` / `timeout` 之类分支没问题，  
但对 `knowledge/action delegation` 不对，因为它们原本希望保留 parent queue 的 merge 语义：

- `KnowledgeResult` / `ActionResult` 默认应该是 `Append`

所以这次把 helper 改成显式接收 `QueueUpdateAction`，并在 delegation low-budget merge 分支里传：

- `QueueUpdateAction::Append`

这样 delegation 在低 budget 下虽然也会 frontload 成两步 `Model` queue`，但不会把原本的 parent queue merge 语义偷偷改坏。

## 这次新增的回归测试

都在：

- `crates/runtime/src/lib.rs`

新增三条 runtime 测试：

- `low_planner_budget_frontloads_permission_denied_recovery_into_single_queue`
- `low_planner_budget_frontloads_timeout_recovery_into_single_queue`
- `low_planner_budget_frontloads_delegation_merge_into_single_queue`

它们共同验证：

- low-budget control observation 只产出一次真正的 planner decision
- frontloaded queue 会完整跑完后续 `Model` steps
- `delegation` 在 low-budget merge 下仍保留 `Append` 语义

这几条测试的意义不只是“测通过了”，而是把这次修的两个关键保证锁死了：

1. 不重复 planning
2. 不半路丢 queue continuation

## 这次刻意没做什么

这次没有继续扩大到：

- 重写 planner 策略本身
- 调整更多 provider 行为
- 扩 trace analytics
- 改 CLI 展示

因为这次的真正问题不是“planner 不够聪明”，而是：

- runtime 没把已有 planner 策略稳定落地

如果这里继续叠更多 planner 规则，只会把问题源头藏起来。

## 验证方式

这次实际跑过：

```bash
cargo test -p xagents-runtime --lib low_planner_budget_frontloads_permission_denied_recovery_into_single_queue
cargo test -p xagents-runtime --lib low_planner_budget_frontloads_timeout_recovery_into_single_queue
cargo test -p xagents-runtime --lib low_planner_budget_frontloads_delegation_merge_into_single_queue
cargo test -p xagents-runtime --lib
cargo test
```

## 给新手的两个补充知识点

### 1. “先 probe 一次看看”在有预算语义的系统里，经常不是免费动作

很多时候写 runtime 很容易出现这种模式：

- 先调用一次函数看看会不会有结果
- 有结果再把真正工作排回正式流程

如果这个函数背后会：

- 计 budget
- 记 trace
- 改内部状态

那这个 probe 就不是免费探测，而是一次真实副作用。

这次就是典型例子：

- `plan_next_turn(...)` 不是简单布尔判断
- 它本身就代表“一轮 planning”

### 2. frontloaded queue 的风险不是“前置太多”，而是“第一步跑完后忘了继续”

很多人会以为 frontload 的难点在于：

- planner 要不要多生成一个 step

但实际工程里更常见的 bug 是：

- planner 已经给了两步 queue
- runtime 也把 queue 写进去了
- 结果第一步完成后，执行器没继续消费第二步

所以做 queue 语义时，永远要同时看三件事：

1. planner 有没有产出 queue
2. event log 有没有记录 queue
3. runtime 有没有真的把 queue 跑完

缺一条，表面看起来“系统会了”，实际上链路还是断的。
