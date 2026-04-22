# 背景

前两片已经把 `ToolResult.error` 这一层协议锁到了：

- `error` 顶层字段仍然存在
- `definitions.ToolError` 仍然暴露 `kind` / `message`

但这还差最后一层：`kind` 指向的 `ToolErrorKind` 枚举值本身。如果只锁到字段名，不锁枚举值列表，错误分类契约仍然可能在不经意间漂掉。

# 主要目标

补一条 protocol 测试，锁住 `ToolErrorKind` 的 schema 枚举值集合。

# 改动概览

这次只改了两处：

- `crates/protocol/src/lib.rs`
- `tutorials/commit/0335-cover-tool-error-kind-schema-enum.md`

新增测试 `tool_result_schema_exposes_error_kind_enum_values()`，直接检查 `tool_result.definitions.ToolErrorKind.enum`，确认它仍然是：

- `Validation`
- `PermissionDenied`
- `ExecutionFailed`
- `Timeout`
- `Cancelled`
- `NotImplemented`

# 关键知识

对错误协议来说，字段名和枚举值是两层不同的契约：

- 字段名决定“有没有这个错误分类入口”
- 枚举值决定“系统实际上承诺了哪些稳定错误类别”

只锁第一层，不足以保护真正的错误分类语义。

# 补充知识

schema 回归里很常见的一种问题是：对象结构没变，但枚举值改名、删减或重排。代码内部有时还能靠默认分支凑合运行，但 replay、审计、外部工具和文档依赖的分类语义已经漂了。所以枚举值本身也值得单独测试。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续扩 CLI 对 `ToolErrorKind` 枚举值的 pretty-json 断言，只先把 protocol 层的枚举契约锁住。
