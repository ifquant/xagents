# 0242 过滤 session index 里的非法 id

## 背景

之前已经收紧了 `FileSessionStore` 的 session id 存储边界：events、snapshots、compactions、trace-summaries 都会先通过同一个 session id 校验入口，避免 `../` 这类输入逃逸 state 目录。

继续复查时发现一个相邻稳健性问题：`list_session_ids()` 会从 `events/` 和 `trace-summaries/` 里的文件名反推出 session id，但它没有复用这套校验。如果目录里出现坏文件名，后续全局 `trace-search` 会把这个坏 id 交给 `resume()`，再在路径解析阶段失败。

## 本次修改

- 新增 `session_id_from_storage_stem(...)`，从磁盘 stem 构造 `SessionId` 前复用 `session_storage_key(...)` 校验。
- `list_session_ids()` 扫描 `events/*.jsonl` 和 `trace-summaries/*.json` 时跳过非法 stem。
- 新增单测覆盖 valid session 与非法 index 文件共存时，只返回合法 session id。

## 取舍

这次不改变写入路径的安全策略，也不放宽 session id 字符集。非法磁盘索引文件会被忽略，而不是让全局查询失败。

一个小知识点：读路径和写路径最好复用同一套标识符校验。否则写入侧安全了，读取/索引侧仍可能被手工文件、旧数据或损坏缓存拖垮。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session file_session_store_ignores_invalid_session_ids_from_indexes
cargo test -p xagents-session file_session_store_rejects_path_traversal_session_ids
cargo clippy -p xagents-session --all-targets --all-features -- -D warnings
git diff --check
```
