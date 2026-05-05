# 0529: turn stop driver foundation

这次提交开始推进 Phase 38，但范围刻意收窄。

目标不是一次把 richer stop lifecycle 和 tool orchestration 全做完，而是先把 **turn 级 stop cause** 变成 typed runtime 事实：

- 哪些 stop 是 command-driven
- 哪些 stop 是 policy-driven
- 哪些 stop 实际上是 failure-driven

并且保证这个事实来自 **最终 resolved outcome**，不是来自中途“本来想这么停”的请求态。

## 这次改了什么

### `crates/core/src/lib.rs`

新增：

- `TurnStopDriver`

当前变体是：

- `Command`
- `Policy`
- `Recovery`
- `Failure`

同时给 `ExecutionEvent::TurnCompleted` 增加：

- `stop_driver: Option<TurnStopDriver>`

这里保持向后兼容：

- 老事件反序列化时默认 `None`
- 当前还不会发射 `Recovery`

`Recovery` 先保留作后续 richer recovery-driven stop 的契约位，避免以后又回到字符串推断。

### `crates/runtime/src/lib.rs`

关键改动不是“多写一个字段”，而是把 `TurnCompleted` 的持久化位置后移。

之前 `record_turn_completed(...)` 太早持久化了 `TurnCompleted`，这样会有一个真实问题：

- post-turn 请求的是 command stop
- 但后续 boundary command dispatch 实际失败了
- session 真正停下来的原因已经变成 failure
- 可事件里仍然可能写成 `Command`

这次把 `TurnCompleted` 的持久化收回到：

- `resolve_recorded_post_turn_outcome(...)`

也就是等 **resolved outcome 真正确定以后** 再写事件。

当前映射规则是：

- `Continue` => `stop_driver = None`
- command 路径最终停下 => `Command`
- `StopAfterTurn` 最终停下 => `Policy`
- hook failure / command dispatch failure 等最终停下 => `Failure`

这样 `stop_driver` 记录的是 runtime 最终承认的 stop cause，不是中途 request 意图。

另外顺手修掉了一条 review 打出的错误处理回归：

- 延后持久化后，一度把 `persist_event(...).await` 写成了 `expect(...)`
- 现在已经恢复成正常 `Result` 传播

所以 session store append 失败时，不会在 finalization path 里 panic。

## 为什么这一步重要

Phase 35 已经有：

- `post_turn` hook
- generation-scoped command queue
- deferred cancel

但这些边界还缺一个统一答案：

- 这次 turn 到底是为什么停下来的

如果没有这个 typed cause，后续 richer stop lifecycle 还是只能靠：

- outcome 字符串
- boundary helper 名称
- 或测试里隐含推断

这会让更高层 orchestration 很难继续收口。

所以这次不是“为了 trace 更好看”，而是在现有 runtime hook 边界上补一个可持续扩展的 stop 语义骨架。

## 这次补了哪些测试

### core

- `TurnCompleted` 带 `stop_driver` 的 round-trip
- legacy 事件缺少 `stop_driver` 时默认回填 `None`

### runtime

focused 覆盖了四类已发射 stop cause：

- `None`
- `Policy`
- `Command`
- `Failure`

另外专门补了一条关键回归测试：

- `post_turn_dispatched_command_failure_records_failure_stop_driver`

它锁住的就是这次 review 打出来的核心风险：

- requested stop 是 command
- effective stop 是 failure
- 事件必须记 `Failure`

## 一条实用经验

当一个 runtime 边界既有“请求态”，又有“最终解析态”时，typed metadata 应该尽量挂在最终解析态上，而不是挂在更早的意图层。

否则一旦中途发生 fallback、dispatch failure 或 recovery rewrite，事件就会开始稳定地记录错误原因，而且这种错误通常只会在后续 replay、analytics 或 manager-side orchestration 里暴露出来。

## 验证

跑过：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib post_turn
cargo test -p xagents-runtime --lib post_turn_dispatched_command_failure_records_failure_stop_driver -- --nocapture
```

后续全量验证见同提交主线程收口。
