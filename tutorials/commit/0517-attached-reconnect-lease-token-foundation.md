# 0517: 为 attached reconnect 补一层 opaque lease token

这次不是继续扩 CLI，也不是把 attached reconnect 直接塞进 runtime command。

原因很简单：

- attached reconnect 现在的真实动作都依赖 `AttachedReconnectHandle`
- 这个 handle 是 runtime 本地句柄
- 如果现在就把它原样抬成 command 或 transport contract，后面会很难收口

所以这次先做一层更稳的基础设施：`opaque lease token`。

## 主要目标

为 attached reconnect 增加一条 transport-neutral 的最小边界：

- 能从当前 owner handle 投影出一个可序列化 token
- 能按这个 token 继续做 inspection
- 能按这个 token 继续做 action attempt

这一步还不做：

- CLI live-control
- bridge / websocket forwarding
- remote manager

## 改动概览

### 1. core 新增 `AttachedReconnectLeaseToken`

落点：

- `crates/core/src/lib.rs`

字段很克制：

- `session_id`
- `task_id`
- `generation`
- `claim_id`

它不是 runtime handle 本身，而是一个可序列化的 lease 身份。

### 2. runtime 增加 lease-token bridge

落点：

- `crates/runtime/src/lib.rs`

新增了这些入口：

- `attached_reconnect_lease_token(...)`
- `inspect_attached_reconnect_lease(...)`
- `attempt_attached_reconnect_lease_action(...)`

内部没有重做 attached reconnect 的状态机，而是：

1. 先把 lease token 还原成当前需要的 attached shape
2. 再复用现有：
   - `inspect_attached_reconnect_handle(...)`
   - `attempt_attached_reconnect_action(...)`

所以这次仍然是 boundary 收口，不是语义重写。

## 为什么不直接把 handle 暴露出去

因为 `AttachedReconnectHandle` 现在是 runtime 内部本地对象，它天然携带：

- 当前进程里的 ownership 语义
- 本地 live registry 假设
- 当前实现形状

如果现在把这个类型直接变成跨层协议承诺，后面 transport / manager 一旦调整，协议也会被锁死。

lease token 的价值就在这里：

- 先把“身份”稳定下来
- 再决定“跨进程怎么流转”

## 关键知识

### 1. opaque token 不等于随便塞一个 UUID

很多时候“opaque token”会被误解成：

- 新建一个随机字符串

但对 reconnect 这种 ownership 语义来说，token 至少要能唯一指向：

- 哪个 session
- 哪一代 live generation
- 哪个 claim

否则后续 inspection 和 action attempt 还得重新回到模糊匹配。

### 2. 先做 inspect / attempt bridge，比先做 remote manager 更稳

因为这样可以先证明一件事：

- 只靠 lease token，这条 attached reconnect 行为链是不是已经闭合

如果本地都闭合不了，直接上 transport 只会把问题放大。

## 补充知识

### 1. “不暴露本地 handle”不等于“现在什么都不能暴露”

工程里更实际的做法通常是：

1. 先定义一个更窄的可序列化 lease
2. 让本地实现也先走这条 lease
3. 再决定 remote manager / transport 怎么消费

这比一开始就说“以后再设计协议”更有落地性。

### 2. foundation slice 最好直接补 parity test

这次两个测试都不是只测“能调用”，而是测：

- lease inspection 和 handle inspection 是否一致
- lease action 和已有 handle-based release path 是否一致

这种 parity test 很适合基础层改动，因为它直接锁住“没有偷偷长出第二套语义”。

## 验证

```bash
cargo test -p xagents-core --lib attached_reconnect_lease_token_round_trips -- --nocapture
cargo test -p xagents-runtime --lib attached_reconnect_lease_inspection_matches_handle_inspection -- --nocapture
cargo test -p xagents-runtime --lib attached_reconnect_lease_action_matches_handle_release_path -- --nocapture
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

## 未覆盖项

- 还没有把 lease token 接进 CLI
- 还没有定义 remote session manager
- 还没有做 transport request/response envelope
- 还没有把 attached reconnect 接进 runtime command family
