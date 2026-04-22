# 背景

上一片已经在 `protocol` 侧把 `ToolResult.error` 的嵌套 schema 锁住了，确认 `ToolError` 里仍然暴露 `kind` 和 `message`。

但 CLI 这边还只验证了 `tool_result` 顶层 `properties` 里有 `error`，没有确认 pretty-json 输出真的把 `ToolError` 定义对象一起暴露出来。

# 主要目标

补一条 CLI 测试，锁住 `tool_result.definitions.ToolError` 在 schema pretty-json 输出里的可见性。

# 改动概览

这次只改了两处：

- `crates/cli/src/main.rs`
- `tutorials/commit/0334-cover-cli-tool-result-error-schema-visibility.md`

新增测试 `schema_bundle_pretty_json_exposes_tool_result_error_definition()`，直接解析 CLI schema pretty-json 输出，确认：

- `tool_result.definitions` 存在
- `definitions.ToolError` 存在
- `ToolError.properties` 里仍然暴露
  - `kind`
  - `message`

# 关键知识

这类断言锁的是“嵌套定义对象是否真实暴露给 CLI 使用者”，不是单纯看顶层 `error` 字段在不在。

如果只看外层 `error`，下游会以为错误 schema 还完整；但如果 `ToolError` definition 丢了，真正做错误解释的工具就已经拿不到稳定契约。

# 补充知识

schema 输出里的嵌套对象常见有两种路径：

- 直接内联在 `properties`
- 通过 `$ref` 指到 `definitions`

`ToolResult.error` 属于第二种，所以 CLI 可见性测试也必须跟着锁 `definitions`，不能只盯顶层 `properties`。

# 验证

本次验证命令：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_exposes_tool_result_error_definition
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续锁 `ToolErrorKind` 的枚举值列表，只先覆盖 `ToolError` 这层 definition 对象及其基础字段。
