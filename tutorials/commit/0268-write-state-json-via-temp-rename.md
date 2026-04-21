# 0268 用临时文件 rename 写入完整 state JSON

## 背景

session storage 里有两类写入：

- events JSONL 是 append-only。
- snapshot、compaction、trace-summary 是完整 JSON 文件重写。

前几轮已经在写入前检查目标路径不是 symlink、目录或其他非普通文件。但完整 JSON 文件仍然通过 `fs::write(...)` 直接覆盖目标路径。

这次把完整 JSON 文件改成同目录临时文件写入后 rename，减少直接覆盖目标路径的风险，同时保留正常重写语义。

## 本次修改

- 新增 `write_regular_file_atomically(...)`。
- 写入流程：
  - 确认 parent 是真实目录。
  - 确认目标路径缺失或是普通文件。
  - 用 `create_new(true)` 创建同目录临时文件。
  - 写入并 flush。
  - 确认临时文件仍是普通文件。
  - rename 到目标路径。
  - 失败时尽量清理临时文件。
- `snapshot(...)`、`write_compaction(...)`、`update_trace_summary_index(...)` 改用该 helper。
- 新增 `file_session_store_rewrites_snapshot_without_temp_sidecar`，覆盖普通 snapshot 重写仍可用，并且不会留下 `.tmp-*` sidecar。
- README 同步说明完整 JSON state 文件采用 temp-rename 写入。

## 取舍

这次不改 events JSONL 的 append 路径。append-only 日志需要的是追加语义，不能简单用 rename 替代；它应该作为单独切片处理。

一个小知识点：完整文件重写和追加日志的安全写法不一样。完整文件适合“写临时文件再 rename”，追加日志则需要围绕 append open flags、锁和日志恢复语义单独设计。

## 验证

```bash
cargo test -p xagents-session file_session_store_rewrites_snapshot_without_temp_sidecar
```
