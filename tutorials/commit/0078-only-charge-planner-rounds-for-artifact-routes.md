# 0078: 只有真正产出 artifact 的 planner route 才计一轮

这次提交继续沿着 Claude Code 主线收紧 control-plane budget，但范围故意压得很小：

- 不改 planner 的 low-budget 策略本身
- 不改 session 级 permission deny 控制流
- 只修正一个更底层的语义问题

一句话说，就是：

- 之前：只要进入一次 planner route，就先扣掉一轮 planner round
- 现在：只有这次 route 真的返回了 `PlanningArtifact`，才扣一轮

## 为什么要做

上一轮已经把 low-budget 前置策略扩到了 control observations：

- `ToolFailureObservation`
- `ReviewObservation`
- `PermissionDeniedObservation`
- `TimeoutObservation`
- `CriticReviewObservation`
- 没有显式 `merge_directive` 的 `DelegationObservation`

但我在补 runtime 侧验证时发现一个更底层的问题：

- `route_request_with_policy(...)` 以前会先执行 `planner_rounds_used += 1`
- 然后才真正调用 planner router
- 即使 router 最后返回 `None`，这一轮预算也已经被扣掉了

这会带来一个很具体的副作用：

1. 用户发来一个显式前缀请求，比如 `shell:...`
2. planner 会先 probe 一次，确认这类输入不需要产出 `PlanningArtifact`
3. 这次 probe 明明没有产出 artifact，却已经吃掉了一轮 planner budget
4. 后面如果真的进入 `permission denied` 或其它 control observation，最后一轮 low-budget recovery 就可能提前没了

这不是 planner 策略错了，而是“预算计费时点”错了。

## 这次改了什么

### 1. `route_request_with_policy(...)` 改成先 route，再决定是否计费

文件：

- `crates/runtime/src/lib.rs`

这次把逻辑从：

1. 先检查 budget 是否已耗尽
2. 先扣一轮 `planner_rounds_used`
3. 再执行 `planner_router.route_request(...)`

改成：

1. 先检查 budget 是否已耗尽
2. 先执行 `planner_router.route_request(...)`
3. 只有结果是 `Some(PlanningArtifact)` 时，才执行 `planner_rounds_used += 1`

也就是现在的语义是：

- `None`：说明这次只是一个“没产出 artifact 的 probe”，不计费
- `Some(PlanningArtifact)`：说明这轮 planning 真正做出了可执行决策，才计费

这个改动不大，但它直接影响 low-budget control recovery 是否能稳定触发。

### 2. 用 helper 级测试直接验证“空 probe 不计费”

新增测试：

- `planner_probe_without_artifact_does_not_consume_last_round`

还是在：

- `crates/runtime/src/lib.rs`

这个测试故意不用更复杂的 session 集成路径，而是直接调用 runtime 私有 helper：

1. 先构造一个 `InitialInput` packet，请求是显式前缀 `shell:printf 'deny recovery\n'`
2. 让 built-in `ModelBackedPlannerRouter` 去 route
3. 断言：
   - 返回 `None`
   - `planner_rounds_used` 仍然是 `0`
4. 再构造一个 `PermissionDeniedObservation` packet
5. 再 route 一次
6. 断言：
   - 返回 `Some(PlanningArtifact)`
   - `planner_rounds_used` 变成 `1`

这样验证更直接，因为这次要证明的不是整条 permission deny session 链，而只是：

- 空 probe 不计费
- 真正有 artifact 的 control observation route 才计费

这比硬追一条更长的集成测试更稳，也更符合这次提交的边界。

## 为什么这次不继续扩大范围

这次我刻意没做两件事：

- 不重写 permission deny 的整条 session-level 行为
- 不顺手改 planner round 在其它统计层面的定义

原因很简单：

- 当前 low-budget control recovery 策略已经存在
- 这次真正要修的是“它为什么有时会被提前耗尽”

如果这里继续把更大的 deny/runtime 行为一起改掉，提交主题会立刻发散成：

- 一部分在修 planner accounting
- 一部分在重写 control-path session flow

这样既不利于审，也不利于回归。

所以这次只做一个明确动作：

- 把 planner round 的扣费点，移动到“已经确定产出 artifact”之后

## 验证方式

这次实际跑过：

```bash
cargo fmt
cargo test -p xagents-runtime --lib planner_probe_without_artifact_does_not_consume_last_round
cargo test -p xagents-runtime --lib
cargo test
```

## 给新手的两个补充知识点

### 1. budget 统计的关键不是“进过函数”，而是“有没有产生有效决策”

很多系统一开始会把“进入某个阶段”直接当成“消耗一次预算”。

但如果这个阶段允许：

- 探测
- 试路由
- 快速判断“不需要动作”

那更合理的计费点通常不是“进函数”，而是：

- 有没有产出真正要被执行的决策对象

这次就是一个典型例子：

- `None` 只是 probe
- `Some(PlanningArtifact)` 才是有效 planning round

### 2. 集成测试不是总比 helper 级测试更高级

这次一开始很容易走到一个误区：

- 想用完整 session 流程去证明 planner accounting 修好了

但那条路径会同时受到：

- permission gate
- runtime control flow
- session event sequencing
- planner low-budget 策略

等多个因素影响。

如果当前提交只是在修一个 helper 的计费语义，最稳的验证往往是：

- 直接测 helper
- 只围绕这次变更真正想保证的语义写断言

这样失败时更容易定位，提交边界也更干净。
