# 背景

到 Phase 36 为止，`xagents` 已经把 same-process control 这条线补得很深了：

- pending approval 有 `request_id`
- session cancel 有统一 command path
- attached reconnect 有 lease token
- runtime command family 已经覆盖 release / interrupt / deferred-cancel

这时候再继续补 runtime helper，收益已经明显下降。  
真正缺的不是“再多一个控制动作”，而是把这些动作提升成 future remote / bridge 都能消费的统一 contract。

# 主要目标

这次不是写 websocket，也不是扩 CLI。  
主要目标只有一个：

- 把 Phase 37 的 transport-neutral remote control-plane foundation 独立落成设计文档

文档要明确：

- 哪些类型可以成为 transport contract
- 哪些 same-process handle 不能外泄
- remote session manager 的最小职责是什么
- controller / viewer / reconnecting controller 该怎么进同一套 envelope

# 改动概览

这次只改了两个文件：

- `notes/claude-code-best-mainline-plan.md`
- `notes/claude-code-best-remote-control-plane-foundation.md`

并新增本教程：

- `tutorials/commit/0521-remote-control-plane-foundation.md`

主计划里把 Phase 37 的两项设计前置条件打勾了：

- transport-neutral control-plane contract
- remote session manager 最小职责边界

新文档则把 contract 细化成了几层：

- request / response / cancel envelope
- session / pending approval / reconnect 三类 target
- controller / viewer / reconnecting controller 三类 actor role
- manager 的 admission / forwarding / reconnect 生命周期职责

# 关键知识

这里最关键的一点是：**same-process handle 不是 remote protocol**。

像这些对象：

- `LiveSessionHandle`
- `AttachedReconnectHandle`
- `ReconnectOwnershipClaim`

它们都非常重要，但它们的重要性在于：

- runtime 内部做 generation / claim fence
- 证明本进程当前调用者还有权执行某个动作

它们不是跨进程消息格式。  
如果把它们直接塞进 protocol，后面 transport 层就会被迫兼容一套不该公开的进程内实现细节。

所以这次文档把边界写得很死：

- transport contract 只承诺可序列化事实
- same-process handle 继续留在 runtime-internal 层

# 补充知识

一个常见误区是“既然已经有 lease token，那 remote control plane 不是差不多了吗”。实际上不是。

`AttachedReconnectLeaseToken` 只证明了一件事：

- attached owner identity 可以投影成一个 transport-safe token

但 remote control plane 还需要另外几层：

- envelope
- actor role
- manager admission
- ownership conflict projection

也就是说，token 是砖，不是整栋楼。

另一个很实用的工程判断是：当一个 phase 已经开始要求你反复回答“这个对象到底该不该外泄成协议”，那通常就说明下一刀应该先写 contract 文档，而不是继续写行为 patch。

# 验证

这次没有改运行时代码，验证只做文档收口检查：

```bash
git diff --check
rg -n "Phase 37|remote control-plane|transport-neutral" notes/claude-code-best-mainline-plan.md notes/claude-code-best-remote-control-plane-foundation.md
```

# 未覆盖项

这次没有做下面这些事：

- 没有新增 websocket server/client
- 没有实现 remote session manager
- 没有扩 CLI live-control 命令
- 没有改 `crates/runtime`、`crates/session`、`crates/protocol`
