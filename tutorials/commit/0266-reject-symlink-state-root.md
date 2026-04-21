# 0266 拒绝 symlink state root

## 背景

前面的 session storage hardening 已经覆盖了 session id、events 文件、snapshot 文件、compaction 文件和 trace-summary 文件这些子路径。

继续审查时还有一个更外层的边界：`FileSessionStore::new(...)` 接收的 state 根目录本身。如果这个 root 是 symlink，后续所有合法 session id 和合法文件名仍然会被带到 symlink 指向的位置。

因为 `FileSessionStore::new(...)` 是同步构造器，直接把它改成 fallible API 会牵动较大。这次选择把校验放在实际读写入口。

## 本次修改

- 新增 `ensure_base_dir_for_write(...)`。
  - 写入前确保 state root 是真实目录。
  - 缺失时自动创建。
  - 已存在但不是目录时拒绝。
- 新增 `ensure_base_dir_for_read(...)`。
  - 读取时缺失 state root 仍按空状态处理。
  - 已存在但不是目录时拒绝。
- `append(...)`、`snapshot(...)`、`write_compaction(...)` 写入前先校验 state root。
- `resume(...)` 和 `list_session_ids(...)` 读取前先校验 state root。
- 新增测试：
  - `file_session_store_rejects_symlink_state_root`
  - `file_session_store_rejects_file_state_root`
- README 同步说明 state root 的读写语义。

## 取舍

读取缺失 state root 仍然保持兼容，返回空 session / 空列表；这符合现有 CLI 初次运行体验。

但 symlink 和普通文件不再被当成“空状态”。这两类代表的是状态根路径被占用或被重定向，应该尽早暴露，而不是让读写逻辑继续猜。

一个小知识点：路径安全要同时看叶子和根。只校验 `events/<id>.jsonl` 这类叶子文件还不够，如果根目录本身已经被替换成 symlink，所有叶子路径都会继承这次重定向。

## 验证

```bash
cargo test -p xagents-session file_session_store_rejects_symlink_state_root
cargo test -p xagents-session file_session_store_rejects_file_state_root
```
