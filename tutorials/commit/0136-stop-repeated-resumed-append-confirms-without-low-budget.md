# 0136 Stop Repeated Resumed Append Confirms Without Low Budget

这一轮继续沿着 `resumed_append_state` 往 control-plane 收口，但收的是一个行为缺口：

- repeated append 的弱确认词
- 在 runtime 侧已经不会 direct resume
- 但如果当前 planner budget 还不低，planner 仍然可能退回普通 resumed-confirmation 路径

也就是说，上一轮的 `Multiple -> Stop` 其实还带着一个隐藏条件：要碰上 low-budget frontload 才会真正发生。

## 1. 问题在哪里

前一轮里我们已经让：

- `resumed_append_state == Multiple`
- 弱确认词如 `ok`

不再直接走 runtime 的 resumed shortcut，而是回到 planner。

但 built-in planner 原本只有在：

- `remaining_planner_rounds <= 1`

时才会把 repeated append 的 `ResumedResumeConfirmationFollowUp` 前置成 `Stop` 型 artifact。

如果 planner budget 还高，这条请求虽然已经不 direct resume 了，却还是会被解释成普通的 resumed confirmation follow-up，而不是显式收口。

这会造成一个不协调：

- runtime 已经认为 repeated append 太多，不该再 shortcut
- planner 却还没有把 repeated append 当成足够强的 stop 信号

## 2. 这轮怎么改

现在 `brains` 在处理恢复态弱确认词时，会优先检查这一组条件：

- 已有 low-budget resumed confirmation 历史
- dominant control kind 是 `ResumedResumeConfirmationFollowUp`
- `resumed_append_state == Multiple`

只要命中，就直接产出：

- `PlanControlKind::ResumedResumeConfirmationFollowUp`
- `queue_update_action = Stop`
- follow-up goal: `finish the resumed confirmation flow and stop after repeated continuation-preserving confirms`

这里不再依赖 `remaining_planner_rounds <= 1`。

换句话说，`Multiple` append 本身现在就是一个独立的收口阈值，而不是 low-budget frontload 的附带优化。

## 3. 为什么这样更对

`ResumedResumeConfirmationFollowUp` 的价值，本来是：

- 在确认式收尾里保留 continuation context

但如果已经多次 append，再继续把弱确认词解释成 continuation-preserving follow-up，语义就会开始漂移：

- 用户说的是“好，就这样”
- 系统却还在继续延长 active queue

这时候即使 planner budget 还够，也没有必要再把 repeated append 当成“还能继续保留上下文”的信号。

更稳的做法是：

- repeated append 一旦达到 `Multiple`
- 对弱确认直接收口成 `Stop`

这样 planner 和 runtime 的判断才重新一致。

## 4. 验证

这轮补了两条关键验证：

1. `planner_route_stops_repeated_resumed_append_confirmations_even_without_low_budget`
   - 直接锁住 planner 行为
   - 即使 `remaining_planner_rounds = 3`
   - repeated append 的弱确认也必须产出 `Stop`

2. `repeated_resumed_append_confirmation_stops_even_without_low_budget`
   - 继续锁住 runtime 行为
   - 即使当前 planner budget 还不低
   - repeated append 的弱确认仍会走 `Stop`

最终全量验证：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

## 5. 这一轮的意义

到这里，`resumed_append_state=Multiple` 已经不只是：

- query 统计
- low-budget 优化
- runtime shortcut gate

而是真正进入了 planner 的常规收口策略。

下一步如果继续推进，最自然的方向就是把这条 repeated-append stop 语义再往 trace/query summary 收一层，让 replay 能直接看出：

- 这是因为 low-budget frontload 收口
- 还是因为 repeated append 本身触发了 stop
