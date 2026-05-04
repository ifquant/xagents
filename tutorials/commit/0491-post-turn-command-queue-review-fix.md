# 0491: post-turn command queue review fix

这次提交只修 `1c1622c` 留下的一个真实 ownership 漏洞，不扩大 `post_turn` 的 public surface。

review finding 很具体：

- 新加的 per-session command queue 只按 `SessionId` 建 key
- 但 `xagents` runtime 的 live state 早就不是“只看 session”了
- 同一个 `session_id` 重新进入 runtime 时，会拿到新的 `generation`
- 所以 queue 如果不带 generation，就会把不同 live execution 的 queued command 混在一起

这会带来两类问题：

1. 旧 generation 留下的 queued command 可能被新 generation drain 到
2. 某个 generation 的 cleanup 可能把另一个 generation 的 queue state 一起清掉

## 为什么这里必须跟 live generation 对齐

这个仓库前面已经把几类 live runtime state 做成 generation-scoped：

- live session registry
- cancel / interrupt ownership
- reconnect claim ownership

原因都是同一个：

- `session_id` 只表示“逻辑上的同一个会话”
- `generation` 才表示“这一次具体的 live execution ownership”

`post_turn` command queue 虽然是这轮新加的结构，但它本质上也是 live execution 的 runtime-local state。

所以它也必须遵守同一个隔离模型，而不是退回到只按 `session_id` 管理。

## 这次改了什么

这次实现非常窄，只动 `runtime`：

- 把 queue key 从 `SessionId` 改成 `SessionId + generation`
- `enqueue / pop / clear` 全部改成 generation-aware helper
- `run_session(...)` 里在共享 turn boundary 上 drain queue 时，显式带上当前 `LiveSessionLease`
- `unregister_live_session(...)` 清 queue 时，也只清当前 generation 自己的 queue

这样之后：

- 新 generation 只会 drain 自己的 queued command
- 旧 generation 的 queued command 即使残留，也不会泄漏给新 generation
- 当前 generation finalize/cleanup 时，也不会顺手把别的 generation 的 queue 清空

## 为什么没有扩大到别的层

这次没有做：

- queue 持久化
- 新 schema / snapshot field
- CLI / core / session / protocol API 调整
- 新 runtime command 类型

原因很简单：review 提出的问题就是 runtime 内部 ownership fence 不够细，不需要借机扩成一套更大的 command system。

## 非 live 路径怎么处理

还有一个细节：

- pending approval resolve 的 finalize path 也会走 `resolve_recorded_post_turn_outcome(...)`
- 但那条路径本身没有 live generation lease

这里没有硬塞一套伪 generation。

处理方式是：

- 有 live lease 时，继续走 generation-scoped queue + drain
- 没有 live lease 时，保持原来的 inline dispatch 语义

这样修完 review finding 就够了，同时不把 waiting snapshot / approval finalize 这条线意外改复杂。

## 这次新增的回归测试

这次新增两条直接针对“同一 session 的 overlapping generations” 的 runtime tests：

1. `stale_generation_command_queue_does_not_leak_into_newer_generation`

- 第一代和第二代在同一 `session_id` 下各自入队一条 command
- stale first-generation unregister 之后
- second generation 只能 pop 到自己的 command
- first generation 的 command 仍然留在自己的隔离队列里

2. `current_generation_command_queue_cleanup_keeps_older_generation_queue_isolated`

- 第一代和第二代各自有自己的 queued command
- current second-generation cleanup 之后
- second generation 的 queue 被清掉
- first generation 的 queue 仍然还在，没有被错清

再加上原有两条竖切片测试继续保留：

- `post_turn_command_queue_can_cancel_session_before_follow_up_turn_is_consumed`
- `post_turn_command_queue_drains_once_and_clears_session_local_state`

一起锁住：

- 真实 `post_turn -> cancel-session` 行为仍然成立
- 同 session 多 generation 的 queue ownership 不再串线

## 这次提交的边界

这就是一次 review fix，不是下一阶段功能开发。

它只保证：

- queue ownership 跟 live runtime state 一样是 generation-scoped
- stale queued command 不会污染新 generation
- cleanup 不会跨 generation 误删 queue state

没有把 command queue 继续扩成通用 orchestration framework。
