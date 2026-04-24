## 背景

到 `0472` 为止，runtime 已经有了 same-process reconnect claim、release 和 claim-aware interrupt。

但还有一块细小却真实的可见性缺口：调用方可以先做 `inspect_attach_reconnect_admission(...)`，看到结果是 `Attachable`，随后一调用 `attach_reconnect_session(...)` 却立刻撞上 `OwnershipConflict`。  
也就是说，旧的 inspection 只能看 boundary，本身还看不到“当前 live generation 已经被别人 claim 住”。

这一步补的就是这个缺口，而且仍然只停留在 runtime-only visibility。

## 这次做了什么

- 新增 claim-aware 的 attach/reconnect admission inspection
- 它保留原来的 boundary 优先级
- 只有在 boundary 仍然是 live attachable 时，才额外检查当前 generation 是否已经被别的 reconnect caller claim 住
- 如果已被 claim，则返回 typed `OwnershipConflict`
- 如果没有 claim，继续返回 `Attachable`

换句话说，它不是新的 mutator，也不是 claim transfer / takeover API，只是把“马上会撞上的 reconnect ownership conflict”提前暴露出来。

## 为什么不直接改旧 API

旧的 `inspect_attach_reconnect_admission(...)` 语义已经稳定：它只回答 session boundary 本身。

如果直接把它改成 claim-aware，会把“boundary inspection”和“ownership inspection”混到一起，让已经存在的调用方无意中吃到语义变化。  
更稳的做法是新增一层更聚焦的 inspection：

- 原 inspection：看当前 boundary 是 attachable、waiting、terminalizing、cancelled 还是 terminal
- 新 inspection：在原 boundary 基础上，再把当前 generation 的 reconnect ownership 也投影进去

这样现有语义不变，新能力也更容易测试。

## 关键边界

这一步最重要的不是 `OwnershipConflict` 本身，而是它的优先级：

- 如果 session 已经 `WaitingForApproval`，就仍然先报 waiting
- 如果 live generation 已经 terminalizing，就仍然先报 terminalizing
- 如果 session 已经 cancelled 或落成 completed / failed / timed_out，也仍然先报这些既有 terminal boundary
- 只有在 boundary 仍然是 live attachable 的时候，才去看 reconnect ownership

同时，旧 generation 的 stale claim 不能继续阻塞新 generation。  
也就是说，ownership visibility 必须跟着 current live generation 走，不能被陈旧 claim 拖住。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 claim transfer / takeover / reclaim API
- 这次没有把 reconnect ownership 延伸到 pending approval resolution
- 这次没有改 CLI、bridge、protocol 或跨进程 reconnect
