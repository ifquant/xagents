# 0540 remote manager bridge shell

这次提交继续推进 Phase 40，但仍然故意停在 transport 之前。

上一提交已经把 manager 侧的只读 session view 固定下来了：后续 websocket / bridge 至少知道“怎么观察一个 session”。这次要补的是再往前一小步，把 manager 真正最容易重复拼装的三段胶水先收口成一个稳定 runtime shell：

- 打开 manager session view
- 转发一条 remote control request
- 对已登记 request 应用 remote cancel
- 每次 mutation 后再刷新同一条 manager view

如果这一步不先做，后面的 websocket / bridge 很容易各自长出一套手工拼法：

- transport 层自己决定什么时候先 `inspect_remote_manager_session_view(...)`
- 自己记得在 `forward_remote_control_request(...)` 之后再补一次 refresh
- cancel 路径自己去拼 request lookup 和 view refresh

表面上都只是“多写两行”，但一旦 transport 多了，manager 语义就会开始分叉。有人会在 request 后刷新 viewer 视角，有人会忘记 refresh，有人会直接读 request registry，有人会绕过 manager view 自己拼 boundary。到那时 websocket/bridge 还没稳定，重复胶水却先变成事实协议了。

所以这一步的目标不是“开始做 bridge”，而是先把 bridge 未来最需要依赖的 runtime entrypoint 固定下来。

## 这次新增了什么

`xagents-core` 新增两个 manager-facing 结果类型：

- `RemoteManagerRequestResult`
- `RemoteManagerCancelResult`

它们都只包含 transport-safe 字段：

- request/response record
- refreshed `RemoteManagerSessionView`

`xagents-runtime` 新增三个薄 wrapper：

- `open_remote_manager_bridge(session_id, actor_role)`
- `apply_remote_manager_request(request)`
- `apply_remote_manager_cancel(session_id, actor_role, cancel)`

这三个 API 不引入任何新的执行语义，只是把既有能力收口成更高一级的 manager shell：

- `open` 直接复用 `inspect_remote_manager_session_view(...)`
- `request` 直接复用 `forward_remote_control_request(...)`，然后读取同一条 persisted request record，再回到 manager view
- `cancel` 直接复用 `apply_remote_control_cancel(...)`，然后回到 manager view

重点是最后一步：刷新 view 时不允许 transport 自己重新拼 snapshot/boundary/request list，而是统一回到已经存在的 manager view 观察路径。

## 为什么 cancel wrapper 还要显式带 `session_id`

`RemoteControlCancelEnvelope` 本身只知道“我要取消哪条 request”，不知道 manager 现在正在看的 session view 是谁。

如果 shell API 偷偷从 registry 里反查 session，再决定刷新哪个 view，看起来省参数，但会把两层语义混在一起：

1. request registry 负责 request lifecycle lookup
2. manager shell 负责“当前 manager 正在看的 session view”

这里显式要求 `session_id`，是为了让 bridge/transport 在调用时就声明自己的 view scope。与此同时，wrapper 也会在成功拿到 cancelled record 后校验 record 里的 `session_id` 是否和调用方给的一致，避免刷新出一张和被取消 request 不一致的 view。

## 这次测试锁住了什么

focused tests 现在至少保证四件事：

- `open_remote_manager_bridge(...)` 返回的就是当前 manager view
- `apply_remote_manager_request(...)` 会同时返回 response、persisted request record、和刷新后的 manager view
- `apply_remote_manager_cancel(...)` 会同时返回 cancelled record 和刷新后的 manager view
- restart 之后，snapshot-backed remote request state 仍然能从新的 bridge shell 流出来

最后一条很关键，因为它说明这层 shell 不是临时 live registry adapter，而是真的站在 Phase 40 已经落地的 durable manager state 之上。

## 本次故意没做的事

- 没改 CLI
- 没改 protocol/schema
- 没做 websocket server/client
- 没做 bridge transport
- 没做 cross-process live forwarding
- 没引入新的 persistence/store

也就是说，这一步只是在 runtime 和 future transport 之间先放一层稳定壳，让后面的 websocket/bridge 可以消费一个已经成形的 manager API，而不是继续直接调用多个低层 helper。

## 两个顺手知识点

1. 当一个高层入口只是组合既有能力时，最稳妥的做法通常不是复制底层逻辑，而是把“重新回到同一条观察路径”当作 API 设计要求。这样可以把状态撕裂风险压回已经被测试覆盖的单一 observation path。
2. Rust 里做这种“更高一级但不新增执行语义”的 wrapper 时，单独给结果类型起名很重要。否则调用方很快就会重新退回 tuple/手工 lookup，新的壳等于没有真正形成稳定 contract。
