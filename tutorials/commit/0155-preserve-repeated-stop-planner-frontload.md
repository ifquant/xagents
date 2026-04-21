# 0155: 保住 repeated-stop 的 planner frontload

这一篇记录的是一个很小，但很重要的 stop-policy 修补：当 `dominant_resume_stop_reason` 已经明确是 `RepeatedContinuationPreservingConfirmation` 时，弱确认词不能因为 `resumed_append_state == Single` 就掉进低预算的 `Append` / `Replace` 分支。

## 这次解决了什么

修补前，`ok`、`sure` 这类弱 resumed confirmation 在 repeated-stop 链上，有机会被 append-state 规则带偏：

- 先看到了 repeated-stop 的语义
- 但又因为 append state 不是 `Multiple`
- 最后走到低预算的 `Append` / `Replace`

这会让本来应该硬停的链继续往下长，metadata 也会丢掉 `resume_stop_reason` 的语义。

这次把 repeated-stop 的判断前移后，planner 会直接 frontload 一个 stop follow-up：

- `frontloaded = true`
- `confirmation_source = LowBudget`
- `status_answer_count` 保留
- `resume_stop_reason = RepeatedContinuationPreservingConfirmation`
- payload 里的 `kind` 仍然是对应的 control kind

## 为什么要这样改

这里的核心不是“让更多情况停下来”，而是让已经被确认过的 repeated-stop 语义优先于 append-state heuristics。

如果继续让 `Single` append state 覆盖 repeated-stop，行为会变成：

- 语义上已经是“该停”
- 路由上却还在“低预算续接”

这会让后续 trace、aggregate 和回放都更难解释。

## 这次验证了什么

这次的回归测试重点放在两类 artifact：

- repeated-stop 的弱确认单状态场景，确认它不会掉进 `Append` / `Replace`
- repeated-stop 和 history-based 的 frontloaded stop artifact，确认 typed metadata 还在

我额外检查了两件事：

- `control.frontloaded` 仍然是 `true`
- `decision.payload["kind"]` 没有被改成别的 control kind

## 一个小知识点

写这种 planner policy 测试时，别只盯着“最后是不是 Stop”。

更稳的检查顺序是：

1. 先断言 control kind
2. 再断言 `frontloaded`、`confirmation_source`、`status_answer_count`、`resume_stop_reason`
3. 最后再看 `queue_update_action` 和 payload kind

这样能更快发现“表面结果对了，但 typed metadata 丢了”的回归。
