# 背景

Phase 37 前两刀分别解决了两件事：

- 先把 remote control-plane 的边界写进文档
- 再把 transport-neutral envelope 类型落到 `crates/core`

但这还只是“有了协议形状”，还没有证明 runtime 真的能消费这些 shape。  
如果停在这里，后面 manager / websocket 还是只能继续猜：

- 哪些请求会被 admitted
- 哪些请求会被 blocked
- viewer 到底能做什么

所以这次补的是 **manager-side admission skeleton**。

# 主要目标

- 在 `runtime` 里新增一个 transport-neutral admission 入口
- 只做 inspection / role gating / typed projection
- 不做真正的 remote transport，不做 websocket，不做 CLI

# 改动概览

这次改了 4 个文件：

- `crates/core/src/lib.rs`
- `crates/runtime/src/lib.rs`
- `notes/claude-code-best-mainline-plan.md`
- `tutorials/commit/0523-remote-control-admission-skeleton.md`

其中最关键的新增是：

1. `core` 新增 `RemoteControlBoundarySummary`
2. `RemoteControlResponseEnvelope` 现在能带 `boundary`
3. `runtime` 新增 `inspect_remote_control_request_admission(...)`

这个 admission 入口目前覆盖三类 transport-safe target：

- `Session`
- `PendingApproval`
- `ReconnectLease`

并且先锁住最核心的 role gate：

- `Viewer` 只能做 `AttachViewer`
- 其他 mutation request 会直接 `Rejected`

# 关键知识

这一步最重要的不是“可以远程执行”了，而是：

- runtime internal handle 已经第一次被**投影**成 transport-neutral summary

例如 runtime 内部还是这些对象：

- `LiveSessionHandle`
- `PendingToolApprovalHandle`
- `AttachedReconnectHandle`
- `ReconnectOwnershipConflict`

但 admission skeleton 返回给 remote 世界的已经不是它们本身，而是：

- `RemoteControlBoundarySummary::Attachable`
- `WaitingForApproval`
- `CurrentOwner`
- `Cancelled`
- `Completed`
- `OwnershipConflict`

这就是 Phase 37 的真正进展：不是先做 transport，而是先把“对外看到什么”稳定下来。

# 补充知识

一个很重要的分层经验是：

- envelope type 解决的是“消息长什么样”
- admission skeleton 解决的是“这条消息现在能不能被接受”
- 真正执行转发解决的是“接受之后怎么跑”

这三层最好分开落。  
如果直接把它们一次性揉在一起，很容易把 role gate、boundary summary、runtime dispatch、transport 错误恢复全部耦在同一个 patch 里，后面既难审计，也难回退。

另一个实用点是：remote admission 的第一批测试不需要覆盖所有 request kind。  
优先覆盖每类 target 的一个代表路径更值钱：

- session: controller cancel
- pending approval: approve
- reconnect lease: attached interrupt
- role gate: viewer reject

这样能最快证明骨架没有偏。

# 验证

这次实际跑过：

```bash
cargo test -p xagents-runtime --lib remote_control_cancel_admission_is_admitted_for_live_controller_request -- --nocapture
cargo test -p xagents-runtime --lib remote_control_viewer_cancel_request_is_rejected -- --nocapture
cargo test -p xagents-runtime --lib remote_control_pending_approve_admission_projects_waiting_request -- --nocapture
cargo test -p xagents-runtime --lib remote_control_attached_interrupt_admission_projects_current_owner -- --nocapture
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
git diff --check
```

# 未覆盖项

这次没有做下面这些事：

- 没有做真正的 remote request forwarding / execution
- 没有实现 websocket server/client
- 没有新增 CLI live-control 命令
- 没有把 `AttachViewer` / `AttachController` 接成完整 manager state machine
