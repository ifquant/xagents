# 0270 追加 event log 后显式 flush

## 背景

上一轮加固了 events JSONL 的打开方式：

- 已存在文件在 Unix 上会比对 dev/inode。
- 缺失文件会用 `create_new` 创建。
- events 仍保持 append-only 语义。

继续检查写入路径时，发现 append 写入事件行后没有显式 flush。虽然 drop file handle 通常会触发刷新，但 session event log 是恢复主数据，写完事件后再更新 trace-summary 派生索引，边界应更明确。

## 本次修改

- `append(...)` 写入 JSON line 和换行后调用 `file.flush().await?`。
- README 同步说明 events append 会先 flush，再更新派生 trace-summary 索引。

## 取舍

这次没有引入 fsync。`flush` 明确把 Tokio buffered write 推到文件句柄；是否需要更强的落盘保证应作为单独 durability policy 讨论，避免把每次事件追加都变成更重的同步落盘。

一个小知识点：flush 和 fsync 不是一回事。flush 处理进程/库层缓冲，fsync 要求操作系统把数据同步到存储设备，成本和语义都更重。

## 验证

```bash
cargo test -p xagents-session file_session_store_appends_existing_event_log
cargo test -p xagents-session append_and_resume_round_trip
```
