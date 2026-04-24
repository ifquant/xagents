# 0482: 修正 control-request matrix 的跨 await 不一致问题

这次提交不是新功能扩张，而是对 `0481` 的一次真实 review fix。

上一刀把 control-request matrix API 落下来了：

- `inspect_control_request_matrix(...)`
- `inspect_pending_tool_approval_handle_matrix(...)`

它们的目标是让 same-process 调用方不用自己 fan out 到多条 inspection，再手工解释 control-request / boundary / ownership state。

但 code review 抓到了一个实际问题：

- 这两条 matrix API 当时是通过多次独立 `await` 拼出来的
- request 一次 `await`
- boundary / pending handle 再一次 `await`
- ownership visibility 又可能来自另一条 inspection

这意味着如果 session 正好在两次 `await` 之间发生变化，matrix 返回值内部可能自相矛盾。

## 旧问题具体会长什么样

例如：

- 先看到 `request: Some(Open ToolApproval)`
- 然后 pending approval 在下一次 `await` 前被 cancel 掉了
- 最终 boundary 变成 `Cancelled`

调用方就会拿到一个逻辑上冲突的 answer：

- request 说“还 open”
- boundary 却说“已经 cancelled”

同样的问题也可能出现在 live ownership 上：

- 第一次观察时 live session 还是 `Attachable`
- 下一次 `await` 前，另一个 same-process caller 抢先拿到了 reconnect claim
- 最终 matrix 返回 `OwnershipConflict`

这等于把两个不同时间点的状态硬拼成一个“看上去是单次 observation”的结构。

## 这次的最小修法

这次没有改 public API，也没有重做 contract。

只做了一件最核心的事：

- 让每条 matrix API 先抓取一次共享底层 observation
- 再只从这同一份 observation 投影最终 matrix

### session 级 matrix

`inspect_control_request_matrix(...)` 现在会先拿到一份统一的 session observation，其中包含：

- 同一次 `SessionRecord`
- 同一次 `SessionControlBoundaryInspection`
- 基于这条 boundary 当场投影出来的 claim-aware boundary

然后：

- request 从这份 observation 推导
- boundary 也从这份 observation 推导

不再各自重新 `await` 一遍。

### pending handle 级 matrix

`inspect_pending_tool_approval_handle_matrix(...)` 现在也先拿一份统一 observation：

- 同一次 record-backed pending inspection
- 同一次 request projection

然后再把它映射成：

- `Current`
- `MissingSnapshot`
- `StaleHandle`
- `NotWaiting`
- `Cancelled`

也就是说，handle matrix 不会再出现“状态已经不是 waiting，但 request 还是旧的 open pending approval”这种跨时态拼装。

## 为什么这一步是最小修法

因为这里真正出问题的不是 public API 设计本身，而是 matrix helper 的内部实现方式。

所以这次刻意不去动：

- 现有 matrix public shape
- 原来的细粒度 inspection API
- approve / deny / cancel / interrupt public mutator
- core / session contract
- CLI / bridge / transport

只把 matrix 内部改成单次 observation 投影。

## 这次补的回归测试

为了让这个 review fix 真正锁住旧 bug，这次补了几条“先观察、后变更”的回归测试。

测试方式不是靠运气等竞态，而是用 test-only hook 强行把窗口固定下来：

1. matrix helper 先抓取 observation
2. 在真正返回前暂停
3. 测试线程在这个窗口里去改变 runtime 状态
4. 再放行 matrix 返回

这样就能精确证明：

- waiting request observation 之后即使立刻 cancel，返回的仍然是同一次 waiting snapshot
- attachable live observation 之后即使立刻出现 reconnect claim，返回的仍然是同一次 attachable snapshot
- current pending handle observation 之后即使立刻 cancel，返回的仍然是同一次 current pending snapshot

如果还是旧的“多次 await 拼装”实现，这几条测试就会很容易拿到互相冲突的组合。

## 这次没有做什么

这次仍然没有做：

- 新的 resolver public API
- control request viewer / CLI surface
- bridge / websocket / remote transport
- approve / deny / cancel / interrupt 全生命周期统一

所以这仍然只是一次 runtime-only consistency fix。

## 验证

按这次 review-fix 要求执行：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check -- README.md crates/runtime/src/lib.rs notes/claude-code-best-mainline-plan.md tutorials/commit/0482-control-request-inspection-matrix-review-fix.md
```

## 结果

到这一步，control-request matrix 的语义终于更像一个真正的“observation snapshot”：

- 它不是多份 inspection 的事后拼装
- 而是单次 observation 的 typed projection

这对后面如果要接更高层 same-process control adapter 或 viewer，会更稳得多。
