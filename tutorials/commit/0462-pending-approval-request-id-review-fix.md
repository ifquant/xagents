## 背景

`0461` 已经把 raw pending approval control surface 补到了 `request_id`，但后续 review 指出一个很实际的问题：新 API 的 approve 路径测到了，deny 路径和部分错误分支还没有被直接打到。

这种缺口不会立刻让实现错误，但会让后续重构时更容易把新入口的错误语义悄悄改坏。

## 主要目标

这次不是继续扩功能，而是把 `0461` 的 review finding 收口成测试：

- 补 `deny_pending_tool_call_request_id(...)` 的直接成功路径测试
- 补 request-id raw API 的 `Cancelled` 分支测试
- 补 request-id raw API 的 `NotWaiting` 分支测试

## 改动概览

- 在 `crates/runtime/src/lib.rs` 里新增了三条 focused runtime tests
- 第一条验证 request-id raw deny 仍然走已有 denial-replan 主线
- 第二条验证 cancelled session 上的 request-id raw approve 会明确报 `session is cancelled`
- 第三条验证 pending approval 已经被 resolve 后，再走 request-id raw deny 会明确落到 `no pending tool approval`

## 关键知识

当一个新 API 只是复用旧执行 body 时，测试不能只测“happy path 能走通”。还要直接打到这个新入口自己负责的 admission 分支，否则你其实只证明了旧 body 没坏，没证明新入口的边界仍然正确。

这次 review fix 就属于这种情况：`request_id` raw API 最容易出问题的地方不是后面的 tool execution，而是前面的 resolve/classification。

## 补充知识

一个实用的测试策略是把 review finding 直接翻译成“哪条 public API、哪类分支、期望什么报错”。这样补出来的测试会非常窄，也更不容易为了“看起来完整”去覆盖一堆不相关场景。

另一个经验是，`Cancelled` 和 `NotWaiting` 虽然都属于“当前不能继续 resolve”，但对调用方来说语义完全不同。前者表示 session 被用户中断，后者表示审批边界已经结束或根本不存在，所以值得单独写测试把它们锁死。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI 的 request-id approve / deny 命令
- 这次没有修改 runtime 生产逻辑，只补测试
- 这次没有进入 bridge / remote reconnect protocol
