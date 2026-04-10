# 0011: 为 resume 增加可消费上下文重建

## 背景

上一版已经有完整历史、active history window 和 compaction summary，但还差最后一层：这些信息虽然都在，却没有被组装成一个“后续执行真正该消费的上下文对象”。如果没有这层，coordinator / planner 想继续执行时，还得自己重新拼：

- latest compaction summary
- active window 起点
- active events
- 当前 turn 数
- 最终输出

这会把恢复逻辑散落到调用侧。

## 主要目标

这次提交主要做三件事：

1. 定义 `ResumedContext`
2. 让 `SessionRecord` 可以直接构造恢复上下文
3. 让 runtime 和 CLI 都能直接拿到这份上下文

## 改动概览

本次改动包括：

- 在 `session` crate 中新增 `ResumedContext`
- 在 `SessionRecord` 上新增 `resumed_context()` 组装方法
- 在 `runtime` 中新增 `resume_context(session_id)` 接口
- CLI `resume` 现在会同时输出 context 视角下的关键字段
- 补测试，验证多轮 search 会话能恢复出稳定的 context 边界

## 关键知识

### 1. 为什么“恢复记录”和“恢复上下文”不是一回事

`SessionRecord` 更接近原始恢复材料，它保留：

- 全量 events
- active_events
- snapshot
- compaction artifact

但真正继续执行时，并不一定需要完整材料本身。更常见的需要是一个已经整理好的 context 视图。把这层显式做成 `ResumedContext`，能让调用方少做很多重复拼装。

### 2. 为什么要把 summary 和 active window 一起看

只看 summary，信息会太粗；
只看 active window，历史脉络又可能丢失。

恢复后的可消费上下文，通常至少要同时包含：

- 压缩后的历史摘要
- 当前仍然活跃的事件窗口

这两部分合起来，才更接近真正能继续跑的上下文。

### 3. 为什么先做 builder，而不是立刻改 planner

现在还没把 `resume_context` 直接接进 coordinator 的下一轮执行入口，但先把 builder 做出来很重要。原因是：

- 数据边界先稳定
- CLI 和测试先能观察
- 后续接 planner 时不会再同时改恢复协议和调度逻辑

这是一个典型的“先钉接口，再接执行”的做法。

## 补充知识

在 agent runtime 里，一个好用的经验是：原始记录结构更适合存储和审计，派生出来的 context 结构更适合继续执行。不要强迫一个结构同时承担这两类职责，否则后期会越来越难维护。

## 验证

本次提交用这些命令验证：

```bash
cargo test
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles run --profile coding-default "search:needle:."
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state resume <session-id>
```

最后一步应能同时看到：

- `context_turns_completed`
- `context_active_window_start_seq`
- `context_active_events`
- `context_summary`

## 未覆盖项

这次还没有做：

- 让 coordinator 真正消费 `resume_context`
- 从 `summary + active_events` 重建 planner prompt
- compact 后的 message normalization
- 多 profile 下不同的恢复上下文策略
- 网络化 / daemon 化后的远程 resume context 协议
