# 0255 拒绝 symlink state 文件

## 背景

前面已经限制了 session id 的路径字符，避免 `../` 这类输入逃出 state directory。

但还有一个相邻风险：如果 state 目录里已经存在 symlink，普通的 `metadata()` 和 `fs::write()` 会跟随这个 symlink。这样即使 session id 本身安全，`events/<session-id>.jsonl`、`trace-summaries/<session-id>.json`、snapshot 或 compaction 文件也可能被重定向到 state 目录外。

## 本次修改

- `is_directory(...)` 和 `is_regular_file(...)` 改用 `symlink_metadata(...)`，不再跟随 symlink 判断文件类型。
- 新增 `ensure_regular_file_or_missing(...)`，写入前拒绝已有 symlink、目录或其他非普通文件。
- 新增 `ensure_directory(...)`，创建目录后确认目标本身确实是目录。
- append events、写 trace summary index、写 snapshot、写 compaction 前都走非 symlink 检查。
- `file_modified_at_ns(...)` 也改用 `symlink_metadata(...)`，避免更新时间读取跟随 symlink。
- 新增 Unix 测试 `file_session_store_rejects_symlink_state_files`，覆盖 events、trace summary、snapshot、compaction 四条 state 写面。

## 取舍

这次不引入平台相关的 `O_NOFOLLOW` 打开选项，因此仍然不是内核级完全消除 TOCTOU race 的实现。但它已经把正常读写路径里的 symlink 跟随行为关掉，并且不新增依赖。

一个小知识点：`metadata()` 会跟随 symlink，而 `symlink_metadata()` 看的是链接本身。安全边界判断通常应该先看链接本身，不能先让系统帮你跳到目标文件。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session file_session_store_rejects_symlink_state_files
cargo test -p xagents-session
cargo clippy -p xagents-session --all-targets --all-features -- -D warnings
```
