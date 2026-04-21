# 0277 runtime parser 保留 malformed 工具路径

## 背景

0275 和 0276 把 tools crate 的输入契约收紧了：

- `filesystem.path` 必须显式非空。
- `search.pattern` 必须显式非空。
- `search.path` 必须显式非空。

继续检查 runtime 侧的 `parse_tool_call(...)` 时，发现 `search:` 前缀仍有一个旧默认：

```text
search:needle
```

会被解析成：

```json
{ "pattern": "needle", "path": "." }
```

这会绕开 tools 层对“缺失 path”的 validation，把 malformed runtime prompt 转成合法的工作区根搜索。

## 本次修改

- `parse_tool_call(...)` 不再为 `search:` 缺失 path 自动补 `"."`。
- `search:needle` 和 `search:needle:` 都会保留 `path == ""`。
- `fs:read:` / `fs:list:` 继续保留空 path，不在 runtime 层改写。
- 新增 parser tests 锁住这些边界：
  - `parse_search_tool_call_preserves_missing_or_empty_path`
  - `parse_filesystem_tool_call_preserves_empty_path`

## 设计原则

runtime parser 只负责把前缀 DSL 映射成结构化 `ToolCall`，不应该替 malformed 输入猜默认值。输入是否合法，应由 tools executor 的统一 schema/validation 边界决定。

这样分层更清楚：

- `search:needle:.` 是明确搜索当前目录。
- `search:needle` 是缺失 path，应走 validation error。
- `search:needle:` 是空 path，也应走 validation error。

## 验证

```bash
cargo test -p xagents-runtime parse_search_tool_call_preserves_missing_or_empty_path
cargo test -p xagents-runtime parse_filesystem_tool_call_preserves_empty_path
cargo test -p xagents-runtime search_turn_can_schedule_follow_up_read
```
