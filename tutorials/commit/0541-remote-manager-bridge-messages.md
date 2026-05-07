# 0541 remote manager bridge messages

## 背景

Phase 40 到上一次提交为止，已经有两层基础：

- durable manager state：remote request record 可以跟着 session snapshot 走，并且重启后还能回退读取
- manager bridge shell：runtime 已经有 `open_remote_manager_bridge(...)`、`apply_remote_manager_request(...)`、`apply_remote_manager_cancel(...)`

但 future websocket / bridge transport 还差一个很具体的问题：它到底应该拿什么消息形状和 runtime 对话？

如果没有这一层，后面的 transport 很容易各自写出不同的胶水：

- 有的 transport 自己约定 “open” 调哪个 wrapper
- 有的 transport 直接把 request/cancel 分成不同 handler
- 有的 transport mutation 后忘了回到同一条 manager view 刷新

那样 websocket 代码还没开始，manager 语义就已经分叉了。

## 主要目标

这次切片只做一件事：在真正的 websocket / bridge transport 之前，先把 manager-facing message shell 定下来。

范围保持很窄：

- 在 `xagents-core` 增加 transport-neutral inbound / outbound bridge messages
- 在 `xagents-runtime` 增加一个统一 message handler
- handler 只路由到已有 wrapper，不重写底层逻辑
- 不碰 CLI
- 不碰 protocol/schema
- 不做真实 IO、socket、daemon 或跨进程 ownership 恢复

## 改动概览

`xagents-core` 新增了两个枚举：

- `RemoteManagerBridgeInboundMessage`
- `RemoteManagerBridgeOutboundMessage`

最小消息形状和 manager 语义一一对应：

- inbound `Open { session_id, actor_role }`
- inbound `Request { session_id, actor_role, request }`
- inbound `Cancel { session_id, actor_role, cancel }`
- outbound `Opened(RemoteManagerSessionView)`
- outbound `RequestResult(RemoteManagerRequestResult)`
- outbound `CancelResult(RemoteManagerCancelResult)`

`xagents-runtime` 新增了统一入口：

- `handle_remote_manager_bridge_message(...)`

这个入口本身不发明新行为，只做一层薄分发：

- `Open` -> `open_remote_manager_bridge(...)`
- `Request` -> 先用外层 bridge scope 覆盖 envelope 的 `session_id + actor_role`，再走 `apply_remote_manager_request(...)`
- `Cancel` -> `apply_remote_manager_cancel(...)`

这样后续任何 websocket / bridge transport，只要把外部 IO 翻译成这三个 inbound message 之一，再把 runtime 返回值翻译出去，就能站在同一条 manager shell 上。

## 关键知识

### 为什么先做 message shell，而不是直接上 websocket

因为 Phase 40 现在真正稳定的是 runtime 语义，不是 transport 语义。

如果在 message contract 还没有收口时就直接做 websocket，transport 层往往会把这些决策偷偷定死：

- 哪些动作算一个 manager command
- mutation 后返回什么结构
- open/request/cancel 是否都刷新同一条 manager view
- restart-backed persisted request state 是否同样可走这条路径

一旦这些决定先散落在 transport 层，再回头统一 contract 就会更贵。

先做 message shell，等于先声明：future transport 只是适配层，不是 manager semantics 的第二实现。

### 为什么 `Cancel` 还要带 `session_id` 和 `actor_role`

`RemoteControlCancelEnvelope` 只描述“取消哪条 request”，并不描述当前 manager 正在看的 view scope。

message handler 继续显式要求：

- `session_id`
- `actor_role`

这样 runtime 在 cancel 完成后，才能回到调用方声明的那张 manager view 上刷新结果，而不是偷偷从 request record 反推一个 session 再假定 transport 想看哪张 view。

### 为什么 `Request` 现在也要带 `session_id` 和 `actor_role`

单独的 `RemoteControlRequestEnvelope` 会把 transport caller 声称的 scope 和 inner envelope scope 混在一起。

如果 bridge message 只携带 envelope，transport client 就能伪造：

- envelope 里的 `session_id`
- envelope 里的 `actor_role`

然后让 runtime 在错误的 manager scope 上执行 request，或者用更高权限的 actor role 冒充当前 bridge caller。

现在 message shell 显式要求：

- 外层 bridge `session_id`
- 外层 bridge `actor_role`
- 内层 `request`

runtime handler 会先用外层 bridge scope 覆盖 inner envelope 的 `session_id + actor_role`，再继续做 admission / forward。

这样 transport 真正拥有的只是 “我以哪张 manager scope 在说话”，而不是 “我可以随意声明 inner envelope 属于谁”。

### 为什么 cancel 现在还要求 actor role 一致

之前 `apply_remote_manager_cancel(...)` 只校验 session 一致，这意味着只要在同一个 session scope 里，一个 manager actor 就可以取消另一个 actor 挂起的 request。

这次先把 contract 收紧到最保守的版本：

- 同 session
- 同 actor role

只有未来真的定义了 “某种 manager actor 可以替别人 cancel” 的显式 contract，再放开这条约束。当前 bridge shell 不提前偷渡这种权限。

## 补充知识

1. 当你准备给未来 transport 留接口时，优先把“动作消息”和“动作结果”固定成 typed contract，再去考虑 socket、schema 或 CLI。这样 transport 就更像翻译层，而不是第二套业务逻辑。
2. Rust 里做这种 message router 时，最稳的写法通常是让 handler 只 match message variant，然后立刻回到已经存在的高层 wrapper。只要开始在 handler 里复制 attach admission、request lookup 或 cancel mutation 细节，后面就很容易出现双份语义。

## 验证

本次 focused 验证覆盖了三层：

- `cargo test -p xagents-core --lib remote_manager_bridge_messages_round_trip`
- `cargo test -p xagents-runtime --lib handle_remote_manager_bridge_message`
- 后续收口时再跑更宽的 `cargo test -p xagents-core --lib`、`cargo test -p xagents-runtime --lib`、`cargo fmt --check`、`git diff --check`

其中 runtime 新增测试至少锁住：

- `Open` 会返回 `Opened(RemoteManagerSessionView)`
- `Request` 会返回 `RequestResult(RemoteManagerRequestResult)`
- `Cancel` 会返回 `CancelResult(RemoteManagerCancelResult)`
- 重启后的 persisted request state 仍然能通过 message handler 路径完成 cancel

## 未覆盖项

这次故意没做：

- websocket server/client
- bridge transport framing
- protocol/schema export
- CLI command surface
- cross-process live forwarding
- session index / manager daemon / transport ownership recovery

所以这一步的定位很明确：它不是 bridge 实现，而是 bridge 实现之前必须先稳定下来的 message-level runtime shell。
