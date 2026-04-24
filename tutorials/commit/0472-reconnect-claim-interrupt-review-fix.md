## 背景

`0471` 给 same-process reconnect owner 增加了 claim-aware interrupt API，但 review 很快抓到一个真实状态泄漏：新 API 在真正走到既有 `cancel_session_with_generation(...)` 之前，就先把 live registry 里的 `cancelled` 位置成了 `true`。

如果后续又被 terminalizing guard 拦下，调用方会收到一个失败，但 live session 已经被提前污染成 cancelled。

## 这次修什么

这次 review fix 最后落成了两层收口：

- `interrupt_attached_reconnect_session(...)` 仍然要求 `AttachedReconnectHandle`
- 它仍然会先确认 `session_id`、`generation`、`task_id`、`claim_id` 都对得上
- reconnect claim helper 不再提前改 live registry
- 共享 `cancel_session_with_generation(...)` 也一起收紧了顺序：先在同一把 live-session 锁里重验 current generation / terminalizing guard 并落 `cancelled` 位，再提前发出 running cancellation，最后才持久化取消事件
- `FileSessionStore` 的 append 打开路径也补了 Unix 下的并发创建 retry：如果 events 文件在 `NotFound -> create_new(true)` 的窗口里被另一条路径先创建出来，就退回正常 append，而不是把取消流程炸成 `EEXIST`

这样失败路径就不会留下半成功状态。

## 改动概览

- 把 `cancel_live_session_with_reconnect_claim(...)` 改成纯校验的 `validate_reconnect_claim_interrupt(...)`
- 删除 helper 内部对 `current_live.cancelled = true` 的提前写入
- 把 `cancel_session_with_generation(...)` 改成通过新的原子 helper 在 live registry 锁内完成 guard + cancelled 置位，避免读取缓存 live state 后再取消的 TOCTOU 漏洞
- 在上述原子步骤完成后，再触发 running cancellation，再写取消事件和 snapshot
- 给 `FileSessionStore::open_append_regular_file(...)` 增加 “AlreadyExists after NotFound” 的安全 retry，收敛 cancel path 和 run loop 并发创建 events 文件时的竞态
- 补强 terminalizing 回归测试：不仅检查错误文本，还验证失败后 `inspect_live_session(...)` 仍然保持 `Terminalizing`

## 为什么这是必要的

这种 bug 的危险点不在于“中断失败了”，而在于“失败了但内部状态已经被改了”。

一旦失败路径也会留下副作用，后面的 attach/reconnect admission、live inspection、甚至其他 mutator 都可能读到一个假的 cancelled 状态。  
这类问题很隐蔽，因为表面上 API 返回的是 error，调用方容易以为 runtime 没有发生变化。

更稳的规则是：

- ownership helper 只负责回答“你有没有资格中断”
- 真正的取消动作只在统一 cancel path 里发生
- 统一 cancel path 也要把 guard 判断和本地状态置位收在同一份 current live state 上，再发取消信号，最后才写持久化事件
- 如果统一 cancel path 失败，live registry 就不应该提前被污染；如果已经有 running tool，也不应该继续和 run loop 并发争同一条事件流
- 对 state store 来说，`NotFound` 不等于“只有我会创建这个文件”。只要 runtime 存在两条可能同时写 events 的路径，就要把 “别人刚创建好” 当成正常并发分支处理

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有改变 reconnect ownership claim 的 admission / release 语义
- 这次没有改 CLI、bridge、protocol 或 cross-process reconnect
- 这次没有改变 pending approval control surface
