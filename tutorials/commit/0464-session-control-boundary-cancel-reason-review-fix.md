## 背景

`0463` 把 session control boundary 收口成了一个统一的 runtime inspection，但 review 随后发现一个真实优先级问题：live registry 里的 cancelled 标记，可能会和已经落盘的 cancelled snapshot 同时存在一小段时间。

如果统一 inspection 只看 live cancelled 分支，就会把 snapshot 里更精确的取消原因覆盖成通用的 `"session cancelled"`。

## 主要目标

这次 review fix 只做一件事：

- 当 live cancelled 和 persisted cancelled snapshot 同时存在时，统一 inspection 必须优先保留 snapshot 的 `final_output`

同时保持：

- live generation 仍然可见
- 没有 persisted snapshot 时，live-only cancelled 仍然返回原来的 generic cancelled fallback

## 改动概览

- 调整 `inspect_session_control_boundary(...)` 的 cancelled 分支优先级
- 先记录 live cancelled 的 `task_id` 和 `generation`
- 如果随后发现 persisted cancelled snapshot，就用 snapshot 的 `final_output`，但把 live generation 一并保留下来
- 增加 mixed-state 回归测试，锁住这个优先级

## 关键知识

这种问题本质上不是“状态值不对”，而是“两个来源都对，但信息量不同”。  
live registry 适合表达当前运行时所有权，snapshot 适合表达持久化终态和最终输出。两者同时存在时，统一 inspection 不能随便选一个来源把另一个来源的信息抹掉。

更稳的做法是：

- 用 live registry 提供运行时代际信息
- 用 persisted snapshot 提供终态输出语义
- 在 unified view 里把两者拼成一个更完整的边界对象

## 补充知识

这种 mixed-state precedence bug 很容易被普通 happy-path 测试漏掉，因为大多数测试只会覆盖“纯 live”或“纯 persisted”状态。  
如果一个 API 在做“统一视图”或“聚合视图”，最好专门补一条 overlap test，直接验证两个来源同时存在时谁优先、哪些字段保留。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI attach/reconnect 行为
- 这次没有修改 live attach 或 pending approval 的 mutator 语义
- 这次没有引入 bridge / remote control protocol
