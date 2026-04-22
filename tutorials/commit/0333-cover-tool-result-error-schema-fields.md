# 背景

前面已经把 `ToolResult` 顶层 schema 字段锁住了，确认它至少还暴露：

- `success`
- `output`
- `error`

但这还不够。`error` 本身是一个嵌套对象，如果只锁外层字段存在，而不锁它内部的 `kind` / `message`，后续 schema 漂移仍然可能把真正有价值的错误契约悄悄削掉。

# 主要目标

补一条 protocol 测试，锁住 `ToolResult.error` 这层嵌套 schema 的关键字段。

# 改动概览

这次只改了两处：

- `crates/protocol/src/lib.rs`
- `tutorials/commit/0333-cover-tool-result-error-schema-fields.md`

新增测试 `tool_result_schema_exposes_nested_error_fields()`，直接检查导出的 `tool_result` schema 里 `error` 的嵌套 schema，确认它仍然暴露：

- `kind`
- `message`

# 关键知识

嵌套 schema 的回归通常比顶层字段回归更隐蔽。

从外面看，`error` 这个字段还在，很多浅层测试都会通过；但如果内部没有 `kind` / `message`，下游其实已经拿不到稳定的错误语义了。

# 补充知识

schema 契约测试可以分两层：

- 顶层对象是否还在
- 嵌套对象内部是否还是那个有用的对象

第一层更像 smoke test，第二层才更接近真实消费面的保护。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续锁 `ToolErrorKind` 枚举值本身，只先锁 `ToolResult.error` 这一层嵌套对象的基础字段。
