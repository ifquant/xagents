# 0486: post-turn hook foundation

这次提交给 `xagents` runtime 加了一条最小可用的 `post_turn` seam，并立刻在这条 seam 上落了一个可验证的竖切片。

## 为什么要做

Phase 35 的目标不是直接做一整套 orchestration framework，而是先把 runtime 里“每个 turn 完成之后”的统一插入点补出来。

之前 runtime 已经有 compaction seam，但 stop / orchestration 还没有一个同样稳定的落点：

- `TurnCompleted` 落盘之后，下一轮 continuation 可能马上被消费
- worker tool turn 成功后，runtime 可能已经把下一轮 coordinator follow-up 预排进队列
- 如果未来要做 stop hooks、post-turn automation、command queue，就需要一个比散落 helper 更稳定的边界

所以这次先做最小骨架，再用一个具体行为证明骨架确实能控住 continuation。

## 这次改了什么

`crates/runtime/src/lib.rs` 里新增了四个基础件：

1. `PostTurnHook` trait
2. `NoopPostTurnHook`
3. `with_post_turn_hook(...)` builder 注入
4. `PostTurnHookContext` + `PostTurnHookDecision`

这个 shape 故意贴近现有 compaction seam：

- 默认实现是 no-op
- runtime builder 注入 trait object
- context 只放 runtime 本地已知、但对后续 orchestration 真正有用的信息
- 决策先保持最小，只分 `Continue` 和 `StopAfterTurn`

当前 context 至少包含：

- `actor`
- `turn_index`
- `outcome`
- `continue_to_next`
- `tool` identity（如果这个 turn 是 tool turn）

## turn boundary 放在哪

这次没有把 hook 塞进 planner 或 tool helper，而是放在统一 turn boundary：

1. 先持久化 `ExecutionEvent::TurnCompleted`
2. 再调用 `post_turn_hook`
3. 最后才进入 compaction checkpoint 或 finalize

这样有两个好处：

- hook 看到的是“已完成且已落盘”的 turn
- hook 仍然能在下一轮 turn 真正被消费前拦住 continuation

## 第一条竖切片

这次落的具体行为很窄：

- 当一个 worker tool turn 已经完成
- 并且 runtime 本来准备继续到下一轮
- hook 返回 `StopAfterTurn`

那么 runtime 会在当前 turn 之后停止，不再消费已经排队好的下一轮 coordinator follow-up。

这正好证明了新 seam 的关键价值：

- 它不是只能观察 turn
- 它真的能在共享边界上改变 continuation

同时又没有把 command dispatch、control request、automation queue 一起做进来。

## 测试怎么证明

这次补了三类 runtime targeted tests：

- no-op hook 不改变现有 worker follow-up 行为
- 已安装 hook 可以在 completed worker tool turn 之后停止 continuation
- hook context 带有未来 orchestration 至少需要的元信息

第二个测试复用了现有的 replanning route：

- 第一轮 worker tool 先成功
- runtime 原本会排入下一轮 follow-up tool
- hook 在 `TurnCompleted` 之后返回 `StopAfterTurn`
- 最终 session 停在第一轮 tool 输出，不会执行 follow-up tool

这条测试正好卡在本次提交真正关心的边界上。

## 这一步没做什么

这次刻意没做：

- command dispatch 挂 hook
- control request 挂 hook
- 通用 automation framework
- README 横切整理

也就是说，这仍然只是 Phase 35 的第一刀。现在我们先拿到一个真实可用、可测试、可继续扩展的 runtime stop seam，后续再把更多 orchestration 面挂进来。
