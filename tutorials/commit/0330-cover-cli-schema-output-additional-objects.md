## 背景

前一片已经把 CLI 的 schema pretty-json 输出从“只检查顶层 key 存在”收紧到“`planner_context_packet` 和 `session_compaction` 必须真的是 schema object，并且带有关键 `properties`”。

但 bundle 里不只这两个对象。`tool_call` 和 `tool_result` 也是对外暴露的正式协议对象，如果 CLI 输出层以后把它们序列化坏了，`protocol` 层的字段测试还在，也拦不住外部消费者读到坏 JSON。

## 主要目标

补一条只属于 `crates/cli` 的窄测试，继续从“输出 JSON 可见性”这一层收紧：

- `tool_call` 必须是 schema object
- `tool_call.properties` 必须暴露关键字段
- `tool_result` 必须是 schema object
- `tool_result.properties` 必须暴露关键字段

这条测试故意不去碰 `protocol/src`，职责就是守住 CLI 对外字符串输出。

## 改动概览

这次只改两处：

- `crates/cli/src/main.rs`
- `tutorials/commit/0330-cover-cli-schema-output-additional-objects.md`

在 CLI 测试模块里新增：

- `schema_bundle_pretty_json_exposes_additional_schema_object_properties()`

测试流程很直接：

1. 调 `export_schema_bundle()` 生成 schema bundle
2. 调 `schema_bundle_pretty_json(...)` 拿到 CLI 最终输出的 pretty JSON
3. 用 `serde_json::Value` 解析后检查：
   - `tool_call.type == "object"`
   - `tool_call.properties` 里至少有 `id`、`tool_name`、`arguments`
   - `tool_result.type == "object"`
   - `tool_result.properties` 里至少有 `success`、`output`、`error`

## 关键知识

这里测的是“CLI 最终边界”，不是内部 Rust 值。

`protocol` 层负责导出 schema；CLI 层负责把 schema bundle 变成用户真正看到的 JSON 文本。只要经过 CLI 这一层，问题就可能出现在：

- pretty-json 序列化路径
- bundle 组装后的输出对象
- 顶层对象某个条目被错误替换成非 object 值

所以这类测试最合理的断言对象就是 JSON 本身。

## 补充知识

为什么不直接比较完整字符串？

因为完整字符串断言太脆，缩进、顺序或别的小格式调整都可能让测试失败，但这些不一定是契约问题。这里用 `serde_json::Value` 解析后再断言 `type` 和 `properties`，能把测试焦点放在“对象可见性”而不是格式噪音上。

## 验证

本次至少运行了：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_exposes_additional_schema_object_properties
cargo test -p xagents-cli
cargo fmt --check
```

## 未覆盖项

这次没有继续扩到 `execution_event` 或 `session_snapshot` 的 CLI 对象级可见性断言，也没有改 `protocol` crate 的 schema 生成逻辑。

如果这条线继续推进，下一批更自然的是把剩余导出对象也按同样方式补齐，形成一套完整的 CLI schema visibility guard。
