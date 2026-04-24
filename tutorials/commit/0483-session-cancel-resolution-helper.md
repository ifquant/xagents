# 0483: 在 runtime 内部收口 session cancel / interrupt resolution workflow

这次提交继续推进 `Phase 34`，但范围仍然严格卡在 runtime-only。

`0480` 已经把 pending approval 的 approve / deny path 收成一套 shared resolution workflow：

- shared selector
- shared prepare
- shared finalize

但 session cancel 这条线还没有跟上。

虽然外部看起来只有三条 same-process mutator：

- `cancel_session(...)`
- `interrupt_live_session(...)`
- `interrupt_attached_reconnect_session(...)`

它们内部其实还只是共用了一层比较薄的 helper，离 `approve / deny` 那种显式 prepare/run/finalize workflow 还差半步。

## 这次为什么只做 runtime 内部收口

因为这一步如果拉大，很容易一下把问题变味：

- 要不要顺手改 CLI cancel / attach / reconnect 表面
- 要不要把 session cancel 变成新的 transport contract
- 要不要把 reconnect ownership / live handle / bridge protocol 一起重做

这些都不是这一刀该碰的。

所以这次只做一件事：

- 保持现有 public mutator signature 和错误语义不变
- 只把 runtime 内部的 session cancel resolution workflow 拆成更清楚的 shared helper family

## 这次具体改了什么

### 1. 新增 session-cancel prepare/run/finalize helper family

这次在 `crates/runtime/src/lib.rs` 里补了三层内部 helper：

- `prepare_session_cancel_resolution(...)`
- `finish_session_cancel_resolution(...)`
- `run_session_cancel_resolution(...)`

结构上直接对齐 `0480` 那条 approve / deny workflow 的写法。

这样三条 public mutator 现在都会先进入同一条 cancel-resolution skeleton，而不是各自散着拼 session record / snapshot / event bookkeeping。

### 2. 把“已取消复用旧结果”变成 prepare 阶段的显式分支

这次把 idempotent cancel 的旧语义保留下来，但位置更清楚了：

- `prepare_session_cancel_resolution(...)` 会先统一拿 record / snapshot / live state
- 如果 session 已经是 `Cancelled`
- 就直接返回现有 cancelled handle

这样：

- 第二次 `cancel_session(...)`
- 第二次 `interrupt_live_session(...)`
- 或者一条 mutator cancel 后，再走另一条 session-id mutator

都能明确复用第一次 cancel 的结果，而不是在 public mutator 里各自判断。

### 3. stale live / reconnect ownership 仍然先失败

这一步最重要的约束不是“更抽象”，而是“不破坏现在的保护边界”。

所以这次刻意保持：

- stale live handle 仍然在进入 resolution 之前失败
- stale reconnect claim 仍然在 claim validation 之后、进入 resolution 之前失败
- 这些失败不会写新 event，也不会覆盖当前已解析的 control request

也就是说，这次 shared helper family 只负责“当前调用真的有资格 cancel 时，如何统一做 resolution bookkeeping”，不负责吞掉 ownership fence。

### 4. finalize bookkeeping 现在只有一处

以前 session cancel 的 event / snapshot / `SessionHandle` 拼装逻辑虽然已经共用了一层 helper，但 prepare / already-cancelled / finalize 还没有显式拆开。

现在 finalize 阶段统一负责：

- 如有 running tool cancellation handle，先发 cancel
- 写入 `ExecutionEvent::SessionCancelled`
- 写 cancelled snapshot
- 追加 `SessionSnapshotted`
- 返回 `SessionHandle`

这样 Phase 34 里 `cancel / interrupt` 的 resolution bookkeeping，终于和 `approve / deny` 有了同一类骨架。

## 这次补的回归测试

为了锁住这次 internal convergence 的行为边界，补了几条 targeted runtime test：

- `cancel_session(...)` 和 `interrupt_live_session(...)` 都会投影到同一类 resolved session-cancel control request
- `interrupt_attached_reconnect_session(...)` 在 claim validation 通过后，会复用同一条 cancel resolution path
- stale live handle / stale reconnect claim 失败后，当前 control-request observation 保持不变
- 第一次通过 live interrupt cancel 后，第二次通过 session-id cancel 仍然复用原有 cancelled 结果

这几条测试的重点不是“有没有变成 cancelled”，而是：

- control-request projection 没有被新 helper 搞乱
- stale ownership fence 仍然先于 resolution 生效
- cross-mutator 的 idempotent cancel 仍然成立

## 这次没有做什么

这次仍然没有做：

- 新的 CLI / bridge / websocket 行为
- 新的 core/session/protocol contract
- attach / reconnect public surface 改造
- cross-process control plane
- stop hook / orchestration hook foundation

所以这一步仍然只是 `Phase 34` 的 runtime-first 同进程收口，不是 transport 层扩张。

## 验证

按这次切片要求执行：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check -- crates/runtime/src/lib.rs notes/claude-code-best-mainline-plan.md tutorials/commit/0483-session-cancel-resolution-helper.md
```

## 结果

到这一步，`Phase 34` 里 approve / deny 和 cancel / interrupt 两组 resolution path 都已经开始拥有同一类 internal workflow skeleton：

- prepare
- action/run
- finalize / resolved-handle reuse

下一步如果要继续往更高层的 stop/control orchestration 推，就不必再从散落的 session cancel helper 重新拆一遍。
