# 0250 把存储目录占位文件视为空目录

## 背景

上一轮把目录扫描里的“非普通文件条目”过滤掉了，但还有一个更外层的边界：如果本应是目录的路径本身被普通文件占用，例如：

- `.xagents-state/events`
- `.xagents-state/trace-summaries`
- `.xagents-state/snapshots/<session-id>`
- `.xagents-state/compactions/<session-id>`

旧逻辑会直接 `read_dir(...)` 并失败。对全局 index 和可选状态目录来说，把这些占位文件视为“没有可扫描内容”更稳健。

## 本次修改

- 新增 `is_directory(...)` helper。
- `list_session_ids()` 只在 `events/` 和 `trace-summaries/` 是目录时扫描。
- `latest_numbered_state_path(...)` 只在 snapshot / compaction 路径是目录时扫描。
- 新增测试覆盖 index 顶层文件占位和 per-session state 文件占位。

## 取舍

这次不改变合法状态文件解析错误的处理。只有“本应是目录但实际不是目录”的扫描入口被当作空目录处理。

一个小知识点：目录扫描前不要只用 `exists()` 判断。`exists()` 只能说明路径存在，不能说明它适合 `read_dir()`。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session file_session_store_treats_index_file_placeholders_as_empty
cargo test -p xagents-session resume_treats_state_file_placeholders_as_absent
cargo test -p xagents-session
cargo clippy -p xagents-session --all-targets --all-features -- -D warnings
git diff --check
```
