# 背景

上一片已经在 `protocol` 侧把 `ToolErrorKind` 的枚举值集合锁住了。

但 CLI 这边还只验证到：

- `tool_result` 顶层字段可见
- `definitions.ToolError` 可见

还没有直接确认 pretty-json 输出里 `ToolErrorKind` 的枚举值列表本身没有漂。

# 主要目标

补一条 CLI 测试，锁住 `tool_result.definitions.ToolErrorKind.enum` 的输出值集合。

# 改动概览

这次只改了两处：

- `crates/cli/src/main.rs`
- `tutorials/commit/0336-cover-cli-tool-error-kind-schema-enum.md`

新增测试 `schema_bundle_pretty_json_exposes_tool_error_kind_enum_values()`，直接解析 CLI schema pretty-json 输出，确认 `ToolErrorKind` 仍然是：

- `Validation`
- `PermissionDenied`
- `ExecutionFailed`
- `Timeout`
- `Cancelled`
- `NotImplemented`

# 关键知识

CLI 层锁这个枚举值列表，不是重复 protocol 测试，而是在确认“最终给用户和外部工具看的 pretty-json 输出”也保持这组稳定分类。

protocol 侧保护的是导出契约；
CLI 侧保护的是展示出来的契约。

# 补充知识

枚举值漂移通常比字段漂移更隐蔽。字段名不变时，很多工具表面上还能继续跑，但统计、过滤、审计和错误分类文案会默默失真。所以枚举值本身值得单独锁。

# 验证

本次验证命令：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_exposes_tool_error_kind_enum_values
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续扩 `ExecutionEvent` 或其他 enum 的 pretty-json 枚举值断言，只先把 `ToolErrorKind` 这条和前面的 `ToolResult.error` 契约闭环补齐。
