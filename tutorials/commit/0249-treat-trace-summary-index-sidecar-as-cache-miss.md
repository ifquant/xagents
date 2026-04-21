# 0249 把 trace summary index 旁路目录当作缓存 miss

## 背景

`trace-summaries/<session-id>.json` 是可重建的派生缓存。此前已经处理了缺失和 JSON 损坏两种情况，但还有一个文件系统边界：如果这个路径是目录或其他非普通文件，`resume()` 会尝试 `read_to_string` 并失败。

既然 trace summary index 不是事实来源，非普通文件也应该按缓存 miss 处理，再从 events JSONL 重建。

## 本次修改

- `load_trace_summary_index(...)` 在读取前检查路径是否是普通文件。
- 非普通文件返回 `None`，复用已有 events fallback。
- 新增 `resume_falls_back_when_trace_summary_index_is_not_file` 测试，覆盖 `trace-summaries/<session-id>.json/` 目录不会阻断 resume。

## 取舍

这次只放宽派生缓存路径的容错。events、snapshot、compaction 仍然是恢复语义的一部分，不按缓存处理。

一个小知识点：缓存路径不只会“缺失”或“内容损坏”，也可能被旁路目录占位。读取缓存前先确认普通文件，可以避免无意义的 IO 错误冒泡。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session resume_falls_back_when_trace_summary_index_is_not_file
cargo test -p xagents-session
cargo clippy -p xagents-session --all-targets --all-features -- -D warnings
git diff --check
```
