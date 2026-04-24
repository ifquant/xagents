## 背景

`0467`/`0468` 已经把 same-process attach/reconnect 做成了 runtime-only attempt API，但它还有一个明显缺口：

- 同一进程里，两个调用方可以对同一个 live generation 连续调用 `attach_reconnect_session(...)`
- runtime 会返回两个 success
- 这意味着“谁拥有这次 reconnect”并不明确

这和 `claude-code-best` 主线里那种 ownership fence 还差半步。live execution handle 已经有 generation fence 了，但 reconnect 本身还没有 claimant 概念。

## 主要目标

这次 slice 只补 runtime 内部的 same-process reconnect ownership 语义：

- attach/reconnect success 时 mint 一个独立 claimant lease
- 同一 live generation 上第二个 same-process attach 返回 typed ownership conflict
- 提供 runtime-only release API
- 保持 generation-scoped，避免旧 claim 卡住新 generation，或 stale release 清掉新 claim

不做：

- CLI reconnect
- bridge / protocol 扩展
- 改写 `LiveSessionHandle` 成“同时承担 execution 和 reconnect ownership”

## 改动概览

- 新增独立的 `ReconnectOwnershipClaim`
- 新增 `AttachedReconnectHandle`，把 `LiveSessionHandle` 和 reconnect claim 一起返回
- 新增 `ReconnectOwnershipConflict`
- runtime 内部增加 reconnect claimant registry，并按 `session_id + generation + claim_id` 管理
- `attach_reconnect_session(...)` 在 attachable 分支里先尝试 claim ownership：
  - 没人持有当前 generation，则返回 success + claim
  - 当前 generation 已被同进程另一个 claimant 持有，则返回 `OwnershipConflict`
- 新增 runtime-only `release_attach_reconnect_claim(...)`

## 关键知识

这里要刻意把两类 ownership 分开：

- `LiveSessionHandle` 代表“这个 live generation 正在执行”
- `ReconnectOwnershipClaim` 代表“这次 same-process reconnect 归谁持有”

如果把两者混成一个 handle，后面很容易把“正在执行的代际 fence”和“重连控制权”搅在一起。  
这次实现保持了原来的 live execution handle 语义，只额外叠了一层 reconnect claimant lease。

## 为什么要做成 generation-scoped

如果 claimant 不是 generation-scoped，会出现两类典型并发 bug：

- 旧 generation 的 claimant 残留，误伤新 generation 的 attach
- 旧 claim 的 release 晚到，把新 generation 或新 claim 直接清掉

所以 release 必须同时看：

- `session_id`
- `generation`
- `claim_id`

只看 `session_id` 肯定不够，只看 `generation` 也不够，因为同一 generation 上 claim 释放后还可能重新 attach 出一个更新的 claim。

## 回归测试

这次专门补了 6 组 targeted tests：

1. 首次 attach 会 claim 当前 generation
2. 第二次 same-process attach 返回显式 ownership conflict
3. release 当前 claim 后可以再次 attach
4. stale release 不会清掉较新的 claim
5. 新 live generation 不会被旧 claimant 阻塞
6. waiting-for-approval / terminalizing / cancelled / terminal sessions 仍优先返回既有 typed blocked reason，而不是 ownership conflict

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI reconnect 命令
- 这次没有进入 bridge / remote reconnect protocol
- 这次没有改 `inspect_session_control_boundary(...)`、`inspect_attach_reconnect_admission(...)`、`attach_live_session(...)`、`interrupt_live_session(...)`
- 这次没有改变 pending approval resolution 语义
