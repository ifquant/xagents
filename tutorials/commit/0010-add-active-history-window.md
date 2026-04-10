# 0010: 为 compaction 增加 active history window

## 背景

上一版已经有 compaction hook、compaction artifact 和 CLI 可见性，但仍然缺一个关键边界：系统知道“压缩发生了”，却还不知道“压缩之后哪些事件算当前有效历史”。如果这个边界不明确，后续 resume、planner、worker 继续执行时，仍然只能面对整条原始 event log。

所以这一步的目标不是做更复杂的总结文案，而是把 compaction 后的有效历史窗口固定下来。

## 主要目标

这次提交主要解决三个问题：

1. 给 compaction artifact 明确记录 active history 从哪里开始
2. 让 `resume` 同时返回完整历史和压缩后的 active history
3. 把默认 compaction 从“只写 summary”升级成“summary + 保留最近窗口”

## 改动概览

本次改动包括：

- 在 `SessionCompaction` 中新增 `active_events_from_seq`
- 在 `SessionRecord` 中新增 `active_events`
- `resume(session_id)` 现在会根据最近一次 compaction 计算 active history
- runtime 的 compaction hook 改为 `HistoryWindowCompactionHook`
- 默认策略会在满足最小 turn 数后，总结旧窗口，并保留最近一段 events 继续作为 active history
- CLI `resume` 输出新增 `active_events` 和 `active_events_from_seq`

## 关键知识

### 1. 为什么完整历史和 active history 要分开

完整历史的作用是：

- audit
- replay
- debug
- 研究系统到底做过什么

active history 的作用是：

- 让 planner 知道当前继续推理时真正要参考什么
- 控制未来上下文大小
- 给后续 summarize / rebuild 提供明确输入边界

这两者都重要，但不应该混成一个列表。

### 2. 为什么先保留“最近窗口”

很多系统一说 compaction，就直接想做复杂的语义总结和重写上下文。但在工程上，更稳的第一步通常是：

- 先定义保留窗口
- 再定义旧窗口如何总结

因为“最近事件通常更相关”是一个很强的默认假设。先把这个假设固化成机制，比直接上复杂模型压缩更容易验证。

### 3. 为什么 compaction artifact 要记起始 seq

如果只知道“压缩过”，但不知道 active history 从哪条 event 开始，恢复时仍然需要猜。把 `active_events_from_seq` 放进 artifact 后，resume 就能稳定地算出：

- 哪部分是旧窗口
- 哪部分仍然是活跃上下文

这会让以后做 planner context rebuild 简单很多。

## 补充知识

事件系统里一个很实用的原则是：不要让“摘要”替代“边界”。摘要可以改写、升级、换算法，但边界一旦不清楚，恢复和继续执行都会变得含糊。先把边界钉死，再迭代摘要质量，通常更稳。

## 验证

本次提交用这些命令验证：

```bash
cargo test
cargo run -p xagents-cli -- run --profile coding-default "shell:false"
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles run --profile coding-default "search:needle:."
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state resume <session-id>
```

最后一步应能看到：

- `events=<总事件数>`
- `active_events=<保留窗口事件数>`
- `active_events_from_seq=<活跃窗口起点>`

## 未覆盖项

这次还没有做：

- token-aware summarization
- compact 后重新构造 planner prompt
- 多级 compaction 合并策略
- 真实模型参与的 history rewrite
- 跨进程 / daemon 的 compacted-context 同步协议
