# 0538 remote request registry snapshot foundation

这次提交对应新的 Phase 40，但范围故意收得很窄：先把 remote manager 的 request record 从“只活在进程内 `HashMap`”推进到“能跟着 session snapshot 落盘并在下一进程里被重新观察到”，先做 durable state foundation，再谈 websocket / bridge。

## 背景

Phase 37 已经有了这些 transport-neutral remote control contract：

- `RemoteControlRequestEnvelope`
- `RemoteControlResponseEnvelope`
- `RemoteControlRequestRecord`
- `RemoteControlSessionSnapshot`

但这些 contract 里最脆弱的一块其实不是 message shape，而是 request registry 的生命周期。

之前 runtime 只有一份进程内：

```rust
Arc<Mutex<HashMap<RemoteControlRequestId, RemoteControlRequestRecord>>>
```

这意味着：

- 同进程里 `remote-request` / `remote-snapshot.requests` 看起来没问题
- 一旦进程退出，这些 request record 就全没了
- 即便 session 自身已经有 snapshot，remote manager 的 request history 也不会跟着回来

如果后面直接往 websocket / bridge 推，transport 层就会被迫自己补历史状态，边界会越来越乱。

## 主要目标

这一步只做三件事：

1. 让 `SessionSnapshot` 在 serde 层携带 `remote_control_requests`
2. 让 runtime 写 snapshot 时把当前 session 的 remote request record 一起写进去
3. 让 inspection 在 live registry 为空时，至少能从 snapshot/resume 恢复出来的 request record 回退读取

明确不做：

- websocket server/client
- bridge protocol 扩展
- cross-process live attach
- 新的独立持久化 store

## 改动概览

### 1. `SessionSnapshot` 增加了 backward-compatible 的 remote request 负载

这里最麻烦的现实约束是：`SessionSnapshot` 已经在多个 crate 里被 struct literal 直接构造。

如果直接给 Rust struct 增加一个公开字段，就会把很多现有 call site 一起打爆。这次的做法是把新增字段收在 serde 负载里，同时给 `SessionSnapshot` 增加两个显式 helper：

- `with_remote_control_requests(...)`
- `remote_control_requests()`

这样旧 snapshot 依然能正常反序列化，新 snapshot 的 JSON 又能真实带上：

```json
"remote_control_requests": [...]
```

### 2. snapshot 写入路径统一带上 session-scoped request records

runtime 现在在三条原有 snapshot 写入路径上统一注入 remote request records：

- waiting-for-approval snapshot
- completed snapshot
- cancelled snapshot

另外还有一个很容易漏掉的时序问题：

- remote request 先以 `Admitted` 注册
- `cancel-session` 之类的 forwarding command 执行时会先写 session snapshot
- request record 真正升级为 `Completed` / `Blocked` 则发生在 forwarding 收尾

如果不补这一步，snapshot 里会永久停在旧的 `Admitted` 状态。

这次的修正是：在 forwarding 把 record 更新到最终状态之后，再通过现有 session snapshot 路径把 latest snapshot 原地回写一次。没有新 store，只是让同一份 snapshot 终于反映最终 request state。

review-fix 之后，这里还多了一层更严格的合并语义：

- 如果 restart 后 live registry 为空，snapshot rewrite 不能把旧 request history 写没
- 如果 restart 后只新注册了部分 live request，rewrite 也不能只保留这些新 request
- 正确行为是“按 request_id 合并 persisted + live，live 覆盖同 id 记录，但不能抹掉只存在于 persisted history 里的旧记录”

这样 Phase 40 才不只是“能读到一次”，而是真的能跨后续 snapshot rewrite 保住 history。

### 3. inspection 开始有最小 standalone fallback

`inspect_remote_control_session_snapshot(session_id)` 现在的优先级是：

1. 先看 live in-memory registry
2. 如果这个 session 在 live registry 里没有 request record，就退回 latest snapshot 里的 persisted records

`inspect_registered_remote_control_request(request_id)` 还是先查 live registry，但现在多了一层 resumed-snapshot cache：

- 只要这个 runtime 进程已经 `resume_session(...)` 过相关 session，或者做过 session-scoped snapshot inspection
- 那么 fresh runtime 也能继续按 `request_id` 查到 snapshot-backed record

review-fix 之后，这里又补了一条更独立的冷启动 fallback：

- fresh runtime 直接按 `request_id` 查找时，不再要求先调用别的 API 预热 snapshot cache
- runtime 会直接扫描最新 snapshot 文件来找匹配的 persisted request，再把该 session 的 request history 回填到本进程 cache

这里故意没有把它说成“完整 remote manager daemon”或“任意 backend 都有同样能力”。当前做的是 file-backed latest snapshot 的 standalone-safe fallback，不是新的全局 request store。

## 关键知识

### 为什么先做 snapshot foundation，而不是直接加 transport

因为 transport 最怕的不是“少一个命令”，而是状态语义漂移。

如果 request lifecycle 只在单进程 `HashMap` 里存在，那么：

- transport layer 必须自己定义历史查找语义
- 断线 / 重启后的 request 观察面会变得不一致
- CLI、manager、bridge 很容易各自补一套 fallback

先把 durable state 固定在 session snapshot 里，后面的 transport 才能只做搬运和转发。

### 为什么 request-id fallback 仍然不是全局索引

因为这次没有引入新的全局索引，也没有单独的 manager store。

`request_id -> session_id` 的全局查找如果要做扎实，通常需要再补至少一层：

- session index
- manager daemon
- 或专门的 request history store

这些都明显超出当前 slice。现在这一步只承诺：已经被 resume / snapshot inspection 触达过的 session，其 remote request record 不会再次退化成“完全查不到”。

review-fix 之后，这句话需要再精确一点：

- 已经被 resume / snapshot inspection 触达过的 session，会进入本进程 snapshot cache
- 即便完全没预热过 cache，fresh runtime 现在也能通过 latest snapshot 文件扫描做一次按 `request_id` 的兜底查找

所以当前边界是“latest snapshot 可独立支撑冷启动 request lookup”，而不是“有了完整历史索引”。

## 补充知识

一个很实用的工程经验是：当你不能安全地给公共 Rust struct 直接加字段时，不要急着做全仓大改。

先问两个问题：

1. 新语义到底是编译期字段，还是序列化边界字段？
2. 当前 slice 的目标是“立刻让所有 API 都知道它”，还是“先把 durable boundary 落稳”？

这次属于后者，所以优先守住 snapshot serde 和 runtime 行为边界，而不是扩大改动半径。

## 验证

这次建议至少跑：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

focused tests 重点覆盖：

- snapshot 新字段 round-trip
- fresh runtime 的 session snapshot fallback
- resumed-snapshot cache 的 request-id fallback
- fresh runtime 的 cold request-id lookup fallback
- restart 后 partial live rewrite 不会抹掉旧 persisted request history
- `apply_remote_control_cancel(...)` 会把 cancelled record 同步回 latest snapshot

## 未覆盖项

- 没有新增 websocket / bridge / protocol message
- 没有承诺 cross-process live attach
- 没有新增独立 request history store
- 没有把 request-id fallback 扩成全局离线索引查询
