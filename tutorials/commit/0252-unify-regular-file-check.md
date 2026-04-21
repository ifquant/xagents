# 0252 统一普通文件检查

## 背景

`load_trace_summary_index(...)` 需要把缺失或非普通文件的 summary index 当作缓存 miss。上一轮实现里先用了同步 `path.exists()`，再用异步 `fs::metadata(...).is_file()` 判断文件类型。

这两个检查可以合并成一个异步 helper，避免同一条读取路径里混用两套文件存在性判断。

## 本次修改

- 新增 `is_regular_file(...)`。
- `load_trace_summary_index(...)` 通过该 helper 同时处理：
  - 路径不存在
  - 路径存在但不是普通文件
  - metadata 读取错误
- 保持原有语义不变：缺失 / 非普通文件返回缓存 miss，其他 metadata 错误继续向外传播。

## 取舍

这次是小型重构，不新增行为测试。已有缺失、损坏、非普通文件三组 trace summary index fallback 测试覆盖该路径。

一个小知识点：文件存在性检查最好集中在 metadata helper 里处理。单独先调 `exists()` 容易和后续 metadata/read 之间产生重复判断和竞态窗口。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session resume_falls_back_when_trace_summary_index_is_missing
cargo test -p xagents-session resume_falls_back_when_trace_summary_index_is_not_file
cargo test -p xagents-session
cargo clippy -p xagents-session --all-targets --all-features -- -D warnings
git diff --check
```
