# 0269 加固 event log 追加打开

## 背景

上一轮把 snapshot、compaction、trace-summary 这类完整 JSON 文件改成了 temp-rename 写入。

events JSONL 不适合同样处理，因为它是 append-only 日志。它需要保留追加语义，但也要避免“写前检查是普通文件，实际 open 时路径被替换”的风险。

## 本次修改

- 新增 `open_append_regular_file(...)`。
- Unix 平台上：
  - 如果 events 文件已存在，先用 `symlink_metadata` 读取目标 dev/inode。
  - 打开文件后读取 opened file metadata。
  - dev/inode 不一致时拒绝写入。
  - 如果 events 文件缺失，用 `create_new(true)` 创建，避免 missing path 被替换成 symlink 后继续写入。
- 非 Unix 平台保留原有普通文件校验 + append open 语义。
- `append(...)` 改用该 helper。
- 新增 `file_session_store_appends_existing_event_log`，确认已有 events JSONL 仍然追加而不是覆盖。
- 既有 `file_session_store_rejects_symlink_state_files` 继续覆盖 events symlink 拒绝。
- README 同步说明 events JSONL 的 append-only hardening。

## 取舍

这次没有把 events JSONL 改成 temp-rename，因为那会改变日志追加模型，并引入合并旧日志内容的问题。

一个小知识点：对 append-only 日志，更关键的是确认“打开的文件就是刚才校验的文件”。在 Unix 上，dev/inode 比路径字符串更接近文件身份。

## 验证

```bash
cargo test -p xagents-session file_session_store_appends_existing_event_log
cargo test -p xagents-session file_session_store_rejects_symlink_state_files
```
