# 0253 覆盖 session 存储 helper 边界

## 背景

前几轮已经把 `FileSessionStore` 的路径安全和状态文件恢复规则收紧：

- session id 不能逃逸 state directory
- snapshot / compaction 只读取编号 JSON 状态文件
- index 扫描会跳过非法 session id、目录和非普通文件

这些行为多数已经有异步文件系统测试覆盖。不过还有两个底层 helper 的输入边界值得单独锁住：

- `session_id_from_storage_stem(...)`
- `is_numbered_state_file(...)`

它们是 index 扫描和 latest state 选择的前置过滤器。单独测试它们可以让后续重构更安全。

## 本次修改

- 新增 `storage_stem_accepts_only_valid_session_ids`。
- 新增 `numbered_state_files_require_20_digit_json_names`。
- 覆盖合法 session id、路径穿越、嵌套路径、非法字符、`.`、`..`、空字符串。
- 覆盖 20 位数字 `.json` 文件名，以及短编号、错误扩展名、非数字字符、过长编号和空 stem。

## 取舍

这次没有改变运行时行为，只补测试。

一个小知识点：`session_id_from_storage_stem(...)` 的输入是“已经从文件名里取出的 stem”，不是完整文件名。因此 `session.v1` 这类带点号的 session id 是合法的；文件扩展名过滤由上游扫描路径负责。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session storage_
cargo test -p xagents-session numbered_state_files_require_20_digit_json_names
cargo test -p xagents-session
```
