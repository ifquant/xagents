## 背景

`0469` 和 `0470` 已经把 same-process reconnect ownership 做成了 runtime-only claimant lease，并补上了 attach admission 到 claim 之间的原子性 fence。

但运行态还有一个剩余缺口：attach/reconnect 成功后，调用方虽然拿到了 `AttachedReconnectHandle` 和 `ReconnectOwnershipClaim`，真正的 live mutator 仍然只有 `interrupt_live_session(...)`，它只看裸 `LiveSessionHandle`。

这意味着 reconnect owner 如果要中断 live generation，还是得退回到不带 claim ownership 的句柄，从而绕过刚刚补出来的 reconnect ownership fence。

## 主要目标

这次 slice 只做一个 runtime-only 收口：

- 给 reconnect owner 补一个 claim-aware interrupt mutator
- mutator 先确认当前调用方仍然拥有这条 `ReconnectOwnershipClaim`
- ownership 校验通过后，继续复用现有 generation-aware interrupt/cancel 路径

不做：

- CLI reconnect
- bridge / protocol 改动
- 新的取消实现分叉

## 改动概览

- `crates/runtime/src/lib.rs` 新增了 `interrupt_attached_reconnect_session(...)`
- 新 mutator 先检查 `AttachedReconnectHandle` 里的 `session_id / generation / claim_id`
- 如果 claim 已释放、同 generation 上已经换成更新的 `claim_id`、或 handle 已经落到旧 generation，就显式返回 stale / not-owner 错误
- 校验通过后，会沿用已有 `cancel_session_with_generation(...)`，不会再写第二套 interrupt / cancel 逻辑
- README 和主线计划同步把这一步写成 same-process runtime-only control mutation，而不是 CLI reconnect 或 bridge/protocol 工作

## 关键知识

reconnect ownership 和 live generation ownership 是两层不同的 fence：

- `LiveSessionHandle` 只负责说明“这是哪个 live generation”
- `ReconnectOwnershipClaim` 负责说明“当前这个 attach/reconnect 调用方是否仍然拥有控制权”

如果 mutator 只校验 generation，不校验 reconnect claim，那么 runtime 虽然已经知道“谁先 attach、谁持有 claim”，真正执行 interrupt 的时候却还是会回退到“谁拿着一个同 generation 的 live handle 都能中断”。

所以这一步的关键不是再造一个新的 cancel path，而是在进入已有 cancel path 之前，把 reconnect ownership 这层 fence 补齐。

## 补充知识

这类 API 的测试重点不是“能不能 cancel”，而是“谁有资格 cancel”。

因此这次测试集中锁住六种情况：

- 当前 reconnect owner 可以中断成功
- 已 release 的 claim 不能中断
- 同 generation 上旧 `claim_id` 不能中断更新 claimant
- 旧 generation claim 不能中断新 generation
- ownership conflict 的 loser 不能伪造 claim 越权中断
- terminalizing 这类既有 blocked state 仍然返回原来的 runtime guard

也就是说，ownership fence 只负责回答“你是不是 owner”；一旦 owner 身份成立，waiting / terminalizing / cancelled / terminal 这些现有 control boundary 仍然按原来的 runtime 语义生效。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI reconnect 或 live control 命令
- 这次没有进入 bridge / remote reconnect protocol
- 这次没有改 `inspect_session_control_boundary(...)`、`inspect_attach_reconnect_admission(...)`、`attach_live_session(...)`、`attach_reconnect_session(...)` 或 pending approval resolution 语义
