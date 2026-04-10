# 0009: 为 session 补 compaction hook

## 背景

前两步已经把 runtime 的 turn loop 和 coordinator planning 边界补出来了，但长会话还有一个空洞：系统虽然能持续写 event log 和 snapshot，却没有正式的 compaction 插点。没有这层边界，后面无论做 summarize、history trimming 还是 context rebuild，都会变成临时插逻辑。

所以这一步不追求“完整压缩算法”，而是先把 compaction 作为正式协议、存储和 runtime hook 落下来。

## 主要目标

这次提交的目标是：

1. 给 event stream 增加 compaction 生命周期事件
2. 给 session store 增加 compaction artifact 持久化
3. 在 runtime finalize 阶段接入一个最小可运行的 compaction hook

## 改动概览

本次改动主要包括：

- 在 `ExecutionEvent` 中新增 `CompactionRequested` 和 `CompactionCompleted`
- 在 `core` 中新增 `SessionCompaction`
- 在 `SessionSnapshot` 中增加 `last_compaction_seq`
- 在 `session` crate 中增加 `write_compaction` 和 `latest_compaction` 恢复能力
- 在 `runtime` 中新增 `CompactionHook` trait、`NoopCompactionHook` 和 `EventSummaryCompactionHook`
- 默认测试 runtime 使用一个轻量 summary compaction hook，turn 达到阈值就生成 compaction artifact
- CLI `resume` 输出现在会显示最近一次 compaction 的 seq 和 summary

## 关键知识

### 1. 为什么 compaction 要独立成 artifact

如果把压缩结果只塞进 snapshot 里，会让 snapshot 同时承担两种职责：

- 会话恢复锚点
- 历史压缩产物

这两个概念相关，但不完全一样。把 compaction 单独落成 artifact，有几个直接好处：

- snapshot 仍然保持“恢复状态”的职责
- summarize 逻辑以后可以单独演进
- resume 时可以同时看到最新 snapshot 和最新 compaction

### 2. 为什么先做 hook，不直接做真正的 trimming

很多系统一上来就想做“自动删历史、自动压缩上下文”，结果边界没定义好，最后回放和调试都很难。先做 hook 的好处是先固定扩展点：

- runtime 在什么时机触发 compaction
- compaction 结果用什么结构存
- 事件流如何反映这次压缩

等这些稳定后，再把 summary 换成真正的 summarize / trim 策略，会安全得多。

### 3. 为什么 threshold-based summary 也有价值

现在的 `EventSummaryCompactionHook` 还很简单，只会在达到最小 turn 数时生成一句 summary。但它已经证明了三件事：

- runtime 可以决定何时触发 compaction
- session store 可以独立写 compaction artifact
- resume 可以把这份 artifact 带回来

这就是后续接更复杂算法时最关键的稳定面。

## 补充知识

做事件系统时，一个实用做法是把“恢复用状态”和“分析用副产物”分开存。前者关心系统怎么继续跑，后者关心系统之前发生了什么、怎么被压缩了。这个分层会让后面做 replay、debug、audit 时轻松很多。

## 验证

本次提交用这些命令验证：

```bash
cargo test
cargo run -p xagents-cli -- run --profile coding-default "shell:false"
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles run --profile coding-default "search:needle:."
```

最后一条多轮链路会触发默认测试阈值下的 compaction，并在 `resume` 时可见最近一次 compaction 信息。

## 未覆盖项

这次还没有做：

- 真正的 summarize / token-aware compaction
- 对 event log 的物理裁剪
- compact 后的上下文重建
- model-driven history compression
- daemon / remote session 的 compaction 协议
