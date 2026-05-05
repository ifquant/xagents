# `claude-code-best` 对照下的 Phase 37 设计：Transport / Remote Control Plane Foundation

## 背景

到 Phase 36 为止，`xagents` 已经把一条很扎实的 same-process control 主线补齐了：

- `ControlRequestRecord` 已经能表达 pending approval / resolved approval / cancelled overlap
- runtime command family 已经能承接
  - `cancel-session`
  - `approve-pending-tool-approval`
  - `deny-pending-tool-approval`
  - attached reconnect `release`
  - attached reconnect `interrupt`
  - attached reconnect `deferred-cancel`
- attached reconnect owner identity 已经有 `AttachedReconnectLeaseToken`

这些能力已经足够强，但它们仍然停在 **同进程 runtime 语言**。

这也是当前 `xagents` 和 `claude-code-best` 的真正差距之一：

- `xagents` 有 same-process typed control surface
- `claude-code-best` 还有 remote / bridge control plane

因此 Phase 37 的第一目标不是继续堆更多 runtime helper，也不是先扩 CLI 子命令，而是定义一套 **transport-neutral control-plane contract**，把现有 same-process surface 和未来 remote transport 隔离开。

## 本阶段要回答的核心问题

Phase 37 不是要实现 websocket server、bridge shell 或 viewer UI。  
它只需要先把下面几件事写死：

1. 哪些对象属于 transport-neutral contract
2. 哪些对象仍然只能留在 runtime-internal same-process 层
3. remote session manager 的最小职责到底是什么
4. controller / viewer / reconnect intent 应该怎么进入同一套 envelope

只要这四个问题没有独立落文档，后续实现很容易再次犯两个错误：

- 把本地 handle 直接变成对外协议承诺
- 先做 CLI / bridge 表层，再倒逼 runtime 去兼容表层偶然形状

## 一、边界总原则

### 1. transport contract 只承诺“可序列化事实”

transport-neutral contract 只能承诺下面这类东西：

- request id
- request target
- request kind
- request state
- request resolution summary
- actor role
- reconnect intent
- ownership conflict outcome
- viewer / controller admission result

它不承诺：

- Rust 进程内句柄
- 内部锁状态
- in-memory callback / cancellation token
- post-turn queue 的具体容器形状

### 2. same-process handle 继续只作为 runtime-internal authority

下面这些对象不能直接升格为 transport contract：

- `LiveSessionHandle`
- `AttachedReconnectHandle`
- `ReconnectOwnershipClaim`

它们的职责是：

- 在进程内证明“当前调用者仍然有权做某个动作”
- 在 runtime 内部为 generation / claim 做 fence

它们不是跨进程消息格式。

### 3. lease token 是跨层桥梁，不是 remote protocol 全部

`AttachedReconnectLeaseToken` 已经说明一件事：

- 可以把 same-process owner identity 压成一个可序列化 token

但它不代表整个 remote control plane 已经设计完成。  
它只是 Phase 37 的第一块砖：

- 证明 runtime internal owner state 可以投影出 transport-safe token
- 证明 command family 可以消费这种 token

下一步要补的是更高一级的 envelope，而不是继续让每种动作都各自裸拿一个 token。

## 二、建议的 transport-neutral contract

本阶段建议新增一组**文档级 contract**，后续再决定落在哪个 crate。

### 1. `RemoteControlRequestEnvelope`

它回答“远端控制层正在请求什么”。

建议字段：

- `request_id`
- `session_id`
- `kind`
- `actor_role`
- `target`
- `payload`
- `created_at` 或逻辑时间戳

语义拆分：

- `request_id`
  - 每次远端控制请求的唯一 id
- `session_id`
  - 这条请求作用到哪个 session
- `kind`
  - cancel / approve / deny / attach / viewer attach / reconnect
- `actor_role`
  - 当前发起者是 controller、viewer 还是 reconnecting controller
- `target`
  - pending approval、session、attached reconnect lease 等
- `payload`
  - 本动作附带的 reason / profile / selector / lease token

### 2. `RemoteControlResponseEnvelope`

它回答“请求结果如何”。

建议字段：

- `request_id`
- `session_id`
- `outcome`
- `control_request`
- `boundary`
- `resolution_summary`

其中：

- `outcome`
  - admitted / blocked / completed / stale / rejected
- `control_request`
  - 当前可见的 `ControlRequestRecord` 或其投影
- `boundary`
  - 当前 session boundary 摘要
- `resolution_summary`
  - 如果动作已经终结，则返回 typed resolution

这里最重要的不是字段多，而是要求：

- response 永远围绕 `request_id`
- blocked 与 completed 都必须能回 typed result

### 3. `RemoteControlCancelEnvelope`

`claude-code-best` 有 `control_cancel_request`。  
`xagents` Phase 37 也应该单独承认这类消息，而不是把它混进普通 request。

原因是：

- 它取消的是一个 control request lifecycle
- 它不一定等于取消 session 本身

建议字段：

- `request_id`
- `cancelled_request_id`
- `reason`

## 三、target 分层

transport-neutral target 不应该直接复用所有内部类型名。  
它应该只有三类一等目标：

### 1. `SessionControlTarget`

用于：

- `cancel-session`
- future stop / interrupt 类 session-level control

建议字段：

- `session_id`
- 可选 `generation`

说明：

- `generation` 是 fence，不是 request identity

### 2. `PendingApprovalControlTarget`

用于：

- approve
- deny

建议字段：

- `session_id`
- `call_id`
- 可选 `request_id`

说明：

- 这里继续保持当前 `request_id` 优先、`call_id` fallback 的兼容策略
- transport contract 应明确这是一个 **selector target**

### 3. `ReconnectControlTarget`

用于：

- attached reconnect release
- attached reconnect interrupt
- attached reconnect deferred-cancel
- future remote reconnect ownership transfer

建议字段：

- `session_id`
- `lease_token`

说明：

- remote contract 不直接暴露 `AttachedReconnectHandle`
- 只允许拿 opaque lease token 做 reconnect-owner 动作

## 四、actor role

Phase 37 必须先把 actor role 写清楚，否则后面 viewer/controller 会混成一个“只要能连上就能操作”的松散接口。

建议最小角色：

- `Controller`
- `Viewer`
- `ReconnectingController`

语义：

### `Controller`

允许：

- cancel session
- approve / deny pending approval
- attach / reclaim controller ownership
- attached reconnect owner actions

### `Viewer`

允许：

- 只读 boundary / control request / trace 摘要

不允许：

- approve / deny / cancel / attach owner mutation

### `ReconnectingController`

用于：

- 原 controller 断线后尝试恢复 control 权限

它不是一个永远独立的新角色，而更像 admission path。  
但在 envelope 里把它显式写出来有价值，因为 manager 侧需要区分：

- 新 controller 抢占
- 旧 controller 恢复

## 五、remote session manager 的最小职责

本阶段不实现 manager，但要把职责边界先锁住。

建议的最小职责：

### 1. session lookup

给定：

- `session_id`

回答：

- session 是否存在
- 当前 boundary 是什么
- 当前是否有 open control request

### 2. controller attach / viewer attach admission

给定：

- actor role
- session id
- 可选 reconnect token / lease token

回答：

- attach 成功
- attach 被 ownership conflict 挡住
- attach 被 waiting / terminalizing / completed / cancelled 等 boundary 挡住

### 3. request forwarding

给定：

- transport-neutral request envelope

manager 负责：

- 验证 actor role 是否允许该 kind
- 验证 target 是否可 resolve
- 转发给 runtime control surface
- 产出 response envelope

### 4. disconnect / reconnect lifecycle

manager 负责维护：

- controller 当前是否在线
- viewer 当前是否在线
- reconnecting controller 是否仍有恢复窗口

但本阶段不要求：

- 持久化 socket state
- 完整的 heartbeat / reconnect retry 策略

### 5. ownership conflict projection

manager 不应该把 runtime conflict 结果抹平成字符串错误。  
它至少要能把下面这些 outcome 投影出来：

- current controller attached
- viewer only
- ownership conflict
- stale reconnect token
- session no longer attachable

## 六、和现有 same-process control family 的映射

Phase 37 不是要推翻已有 runtime-only surface，而是把它作为 manager 的执行底座。

建议映射如下：

- `attempt_session_control_action(...)`
  - 作为 session-level controller mutation executor
- `attempt_pending_tool_approval_action(...)`
  - 作为 pending approval executor
- `attempt_attached_reconnect_action(...)`
  - 作为 owner-only reconnect action executor
- `inspect_same_process_control_action_availability(...)`
  - 作为 manager 侧 admission / explain 基础

换句话说：

- same-process control family 是 execution kernel
- transport-neutral envelope / manager 是 admission + forwarding shell

不要再把 manager 做成第二套执行语义。

## 七、这轮明确不做什么

本阶段明确不实现：

- websocket server/client
- bridge shell
- CLI live-control 新子命令
- viewer UI
- cross-process reconnect claim persistence
- protocol/schema-only 展示层扩写

这些都必须等 contract 和 manager boundary 稳定后再做。

## 八、建议的下一步实现顺序

### 1. 先落 contract types

优先级最高的是：

- request envelope
- response envelope
- cancel envelope
- actor role
- transport-neutral target

### 2. 再落 manager-side admission skeleton

只做：

- session lookup
- attach admission
- request forwarding skeleton

不做真实 transport。

### 3. 最后再接 CLI / bridge / websocket

此时 CLI 才应该成为 thin adapter：

- CLI 只负责把参数转成 envelope
- manager / runtime 负责真实语义

## 九、完成标准

这一阶段完成时，至少要满足：

- `xagents` 有一份独立于 CLI/websocket 的 remote control-plane contract 文档
- same-process handle 与 transport contract 的边界被明确写死
- remote session manager 的最小职责已经单独成文
- 后续实现不需要再从零讨论 viewer/controller/reconnect 的语义
