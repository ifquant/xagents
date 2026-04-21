# 0275 拒绝 malformed readonly tool call

## 背景

上一轮已经让 `shell` 工具在缺少 `command` 时返回 validation error。继续检查 readonly 工具时，发现 `filesystem` 和 `search` 也存在默认参数：

- `filesystem` 缺 `action` 时默认 `read`，缺 `path` 时默认 `.`
- `search` 缺 `pattern` 时默认空字符串，缺 `path` 时默认 `.`

这些工具虽然是 readonly/auto-allowed，但 malformed call 不应该被解释成“读当前目录”或“用空 pattern 搜索当前路径”。readonly 不等于可以放宽输入契约。

## 本次修改

- 新增 `required_string_argument(...)` helper，统一校验必填字符串参数。
- `filesystem` 明确要求：
  - `action`
  - `path`
- `search` 明确要求：
  - `pattern`
  - `path`
- `search.pattern` 还必须非空，避免空 pattern 把目标文件内容近似全量吐出。
- 新增测试：
  - `filesystem_rejects_missing_required_arguments`
  - `search_rejects_missing_or_empty_pattern_argument`

## 设计原则

工具 schema 写了 required，并不意味着低层 executor 可以假设调用方永远正确。runtime、planner、未来外部 API 都可能构造 `ToolCall`，所以 executor 要守住最低输入契约。

这次没有改变合法调用：

- `fs:read:<path>` 仍会传入 action/path。
- `fs:list:<path>` 仍会传入 action/path。
- `search:<pattern>:<path>` 仍会传入 pattern/path。

变化只发生在字段缺失、类型错误或空搜索 pattern 的 malformed call。

## 验证

```bash
cargo test -p xagents-tools filesystem_rejects_missing_required_arguments
cargo test -p xagents-tools search_rejects_missing_or_empty_pattern_argument
cargo test -p xagents-runtime full_shell_flow_persists_session
```
