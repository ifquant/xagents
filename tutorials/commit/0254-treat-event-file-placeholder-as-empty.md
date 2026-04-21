# 0254 把 events 文件占位当作空事件流

## 背景

`FileSessionStore::resume(...)` 读取事件日志时，之前用同步 `events_path.exists()` 判断是否存在。

这有两个问题：

- 它和 session store 里已经统一的异步 metadata helper 风格不一致。
- 如果 `events/<session-id>.jsonl` 这个路径被目录占位，`exists()` 会返回 true，随后 `read_to_string` 会因为目标不是普通文件而失败。

前几轮已经让 `trace-summaries`、`snapshots`、`compactions` 的目录占位更可恢复。events 路径也应该遵守同一类读取侧容错规则。

## 本次修改

- `resume(...)` 改用 `is_regular_file(&events_path).await?` 判断 events JSONL。
- 如果 events 文件缺失或不是普通文件，恢复结果按空事件流处理。
- 新增 `resume_treats_event_file_placeholder_as_empty`，覆盖 events 路径被目录占位的情况。
- README 同步说明：events JSONL 的缺失 / 非普通文件会被视为空事件流；snapshot 和 compaction 的合法状态文件损坏仍然暴露错误。

## 取舍

这次只放宽“缺失或非普通文件”的读取侧恢复，不吞掉合法 events JSONL 的内容损坏。

一个小知识点：恢复路径里应该优先判断“是不是我们愿意消费的文件类型”，而不是只判断“路径是否存在”。存在但类型错误的路径，通常来自中断写入、手工误操作或测试占位。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session resume_treats_event_file_placeholder_as_empty
cargo test -p xagents-session
cargo clippy -p xagents-session --all-targets --all-features -- -D warnings
git diff --check
```
