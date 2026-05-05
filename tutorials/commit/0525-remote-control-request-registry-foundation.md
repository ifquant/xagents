# 0525: remote control request registry 基础层

本次提交继续推进 Phase 37，但仍然停在 manager 内核，不碰 websocket、bridge 或 CLI。

## 背景

上一刀已经补了：

- transport-neutral remote control envelope
- manager-side admission skeleton
- `RemoteControlRequestRecord`

但 manager 仍然缺一个最小 registry。  
没有 registry，后续这些事情都会继续散落在临时变量里：

- request lifecycle lookup
- request cancel / disconnect 投影
- forwarding 前后的 record 回写

所以这刀先补 **request registry foundation**。

## 这次改了什么

### 1. runtime 新增 manager-side request registry

在 `crates/runtime/src/lib.rs` 里新增了一份 runtime 内部 registry：

- key: `RemoteControlRequestId`
- value: `RemoteControlRequestRecord`

它不是 transport，不做持久化，也不做跨进程同步。  
当前只是 manager-side foundation。

### 2. 新增三个最小 API

#### `register_remote_control_request(...)`

行为：

- 先复用 `inspect_remote_control_request_record(...)`
- 得到 admission-projected record
- 再把 record 写入 runtime 内部 registry

这意味着 manager 现在第一次能把 remote request 作为稳定对象登记下来。

#### `inspect_registered_remote_control_request(...)`

行为：

- 按 `request_id` 读取当前已登记 record

这样后面 manager 才有 lookup 基础，而不是每次都回头重新拼 envelope。

#### `apply_remote_control_cancel(...)`

行为：

- 读取 registry 里的既有 request record
- 复用 `RemoteControlRequestRecord::apply_cancel(...)`
- 把 cancelled record 回写到 registry

这一步的意义是把 disconnect/cancel 也拉回同一条 request lifecycle 线。

## 为什么这一步先做

因为 Phase 37 下一步虽然会走向 forwarding execution，但如果没有 registry：

- forwarding 前的 admission 结果没地方挂
- forwarding 后的 completed/blocked/stale/cancelled 也没地方稳定回写
- transport 断开时只能靠临时 envelope 做字符串式恢复

先把 registry 补上，后面再做 forwarding skeleton 才不会返工。

## 测试覆盖

这次补了三类 runtime 测试：

- `register_remote_control_request_stores_admission_record`
- `apply_remote_control_cancel_updates_registered_record`
- `apply_remote_control_cancel_ignores_unknown_request_id`

同时继续保留之前的：

- admission skeleton 测试
- request record projection 测试

## 验证

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
git diff --check
```

## 本次刻意没做

- 不做 websocket / bridge transport
- 不做 remote request 真正 forwarding execution
- 不做 registry 持久化
- 不做 CLI live-control 表层命令
