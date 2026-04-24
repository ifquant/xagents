## 背景

上一提交把 same-process live attach admission 做成了 typed runtime API，调用方现在能区分 `Attached`、`NotLive`、`Cancelled`、`Terminalizing`。

代码审查随后指出一个边界问题：runtime 里的 live registry 允许 `cancelled` 和 `terminalizing` 同时为真，但 admission 逻辑先判断了 `terminalizing`，会把真实的取消状态遮住。

## 主要目标

把 attach admission 的状态优先级收紧成更可靠的语义：

- 只要当前 generation 已标记 `cancelled`，就优先报告 `Cancelled`
- `Terminalizing` 只表示尚未取消、但已经进入收尾

## 改动概览

- 调整 `inspect_live_session_attach(...)` 的判定顺序，先判断 `cancelled`，再判断 `terminalizing`
- 新增回归测试，覆盖 `cancelled + terminalizing` 同时存在时必须返回 `Cancelled`

## 关键知识

runtime 内部的状态位并不天然互斥。只看“代码里定义了几个布尔值”还不够，必须回到真实写入路径去看它们是否可能叠加。

这次就是典型例子：`cancel_session_with_generation(...)` 会先把 live session 标记为 `cancelled`，而 `run_session(...)` 在 finalize 前又可能已经把它标成 `terminalizing`。如果 admission API 只按“更像流程后段”的状态优先，就会丢掉更关键的控制面语义。

## 补充知识

在这种 review-fix 场景里，最值钱的测试不是“再测一次正常路径”，而是把审查指出的重叠状态单独固化成回归测试。这样以后如果有人又调整状态顺序，测试会直接把问题打出来。

另一个经验是：对外暴露 typed result 时，要先定义哪种状态更有信息量。这里 `Cancelled` 比 `Terminalizing` 更强，因为它直接决定调用方还能不能继续发控制动作。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有引入新的 CLI attach/control 命令
- 这次没有做跨进程 attach/reconnect 或 bridge protocol
- 这次没有改变 `interrupt_live_session(...)` 的返回语义
