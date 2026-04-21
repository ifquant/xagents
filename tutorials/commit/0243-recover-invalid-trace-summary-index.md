# 0243 从损坏的 trace summary index 恢复

## 背景

`trace-summaries/<session>.json` 是从事件流派生出来的缓存。上一轮已经让全局 session id 列表忽略非法 index 文件名，但还有一个相邻问题：如果某个合法 session 的 trace summary index JSON 损坏，`resume()` 会直接失败，进而让全局 `trace-search` 失败。

因为 events JSONL 才是事实来源，summary index 损坏时更合理的行为是把它当成缓存 miss，然后从 events 重建。

## 本次修改

- `load_trace_summary_index(...)` 遇到 JSON 解析失败时返回 `None`，让调用方走已有的 events fallback。
- 保留文件读取错误的传播；只有派生缓存内容损坏会降级。
- 新增 `resume_falls_back_when_trace_summary_index_is_invalid` 测试，覆盖坏 summary index 能从 events 重建 trace summary。

## 取舍

这次不改变 events、snapshot、compaction 的错误策略。它们仍然是恢复语义的一部分，解析失败应该暴露错误。只有 trace summary index 被当成可重建缓存处理。

一个小知识点：缓存文件的容错策略应低于事实来源。这里 events JSONL 是事实来源，trace summary index 是加速查询和展示的派生数据，因此缓存坏了不应该阻断恢复。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session resume_falls_back_when_trace_summary_index_is_invalid
cargo test -p xagents-session resume_falls_back_when_trace_summary_index_is_missing
cargo clippy -p xagents-session --all-targets --all-features -- -D warnings
git diff --check
```
