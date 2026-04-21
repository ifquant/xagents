# 0267 覆盖缺失 state root 的兼容语义

## 背景

上一轮让 `FileSessionStore` 拒绝 symlink / 普通文件形式的 state root。这个安全收紧有一个需要明确保留的兼容语义：

- 缺失的 state root 不是错误。
- 读取缺失 state root 应该表现为空 state。
- 写入缺失 state root 应该自动创建目录。

这是 CLI 首次运行和临时测试目录的基础体验。如果只测“坏 root 被拒绝”，未来很容易在重构时把缺失 root 也误改成错误。

## 本次修改

- 新增 `file_session_store_treats_missing_state_root_as_empty_on_read`。
  - `resume(...)` 返回空事件、空 active window、无 snapshot、无 compaction。
  - `list_session_ids(...)` 返回空列表。
  - 读取不会创建 state 目录。
- 新增 `file_session_store_creates_missing_state_root_on_write`。
  - `append(...)` 会创建缺失 state root。
  - 写入后 `list_session_ids(...)` 能看到新 session。

## 取舍

这次不改实现，只补回归测试。

一个小知识点：安全 hardening 常常有两面测试。一面是拒绝危险输入，另一面是明确保留合法的宽容行为。缺少后一类测试，后续维护者可能把“更严格”误理解成“一切不存在都报错”。

## 验证

```bash
cargo test -p xagents-session missing_state_root
```
