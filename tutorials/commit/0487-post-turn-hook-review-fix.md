# 0487: post-turn hook review fix

这次提交只修 `0486` 留下的两个真实问题，不扩大 `post_turn` hook 的公共接口。

## 问题一：hook `Err` 会把 run 卡死在 finalize 之前

`0486` 里的实现顺序是：

1. 先写 `TurnCompleted`
2. 再执行 `post_turn_hook`
3. hook 返回 `Err` 就直接把错误往外抛

这会带来一个很糟的后果：

- 当前 turn 明明已经完成
- 但 runtime 可能在进入统一 finalize / snapshot / live-session cleanup 之前就退出
- 对 live run 来说，这会把 live registry 残留成 phantom live session

这次修复把 hook `Err` 改成 runtime 内部失败结果，而不是直接把 run 弄成早退异常：

- hook 失败仍然会让当前 session 失败
- 但失败会沿着原本的 runtime finalize 路径收口
- `SessionCompleted` / snapshot / live-session 清理仍然会正常发生

所以现在 hook 失败不再是“半路炸掉”，而是“正常失败完成”。

## 问题二：`TurnCompleted.continue_to_next` 会撒谎

`0486` 还有一个日志一致性问题：

- runtime 先按“原本准备继续”写 `continue_to_next: true`
- hook 随后再返回 `StopAfterTurn`

结果就是事件日志会说“会继续”，但 runtime 实际已经停了。

这次修复把顺序收成：

1. 先让 hook 给出结果
2. 再把有效的 `continue_to_next` 写进 `TurnCompleted`

注意这里没有改 public hook context：

- hook 看到的 `PostTurnHookContext.continue_to_next` 仍然是“hook 介入前的原始 continuation 意图”
- 事件日志里的 `TurnCompleted.continue_to_next` 则变成“hook 介入后的最终有效结果”

这样后续 orchestration 仍然能知道：

- runtime 原本想不想继续
- 以及最终到底有没有继续

## 这次测试怎么锁

这次把测试重点从“hook 被调用了”收紧成“runtime 状态和事件日志一致”：

- stop-after-turn 测试现在要求 worker `TurnCompleted.continue_to_next == false`
- 同时仍然要求 follow-up coordinator turn 没有被消费
- 新增 hook error 测试，要求：
  - live task 最终返回 `Failed`
  - session 仍然 finalize 并可 resume
  - live session registry 已经清空，不会留下 phantom live entry

## 边界

这次仍然只修 runtime 内部实现，没有做：

- 新的 public hook API
- 新的 orchestration event 类型
- command dispatch / control request 的更大统一

也就是说，这还是一个 review-fix，不是新一轮功能扩张。
