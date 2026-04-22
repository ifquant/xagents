## 背景

前面已经把 `planner_context_packet` 和 `session_compaction` 放进 schema bundle，也在 `protocol` 层锁住了部分关键字段。但 CLI 这一层原先只验证 pretty-json 输出是不是一个稳定的顶层对象，以及 key 顺序是否固定。

这还不够。因为 CLI 真正暴露给外部的是序列化后的 JSON 文本，如果以后某次改动让某个顶层条目退化成了非对象值，或者 `properties` 意外丢失，单看顶层 key 仍然会“通过”。

## 主要目标

补一个只属于 `crates/cli` 的窄测试，确认 pretty-json 输出里：

- `planner_context_packet` 是 schema object
- `session_compaction` 是 schema object
- 这两个对象在 JSON 输出里都带着我们关心的 `properties`

这样可以把 CLI 可见性再往前推一层，而不用去碰 `protocol/src` 的 schema 生成逻辑。

## 改动概览

这次只改了一个测试文件：

- `crates/cli/src/main.rs`

新增测试 `schema_bundle_pretty_json_exposes_schema_object_properties()`，做了三件事：

1. 调用 `export_schema_bundle()` 生成 bundle
2. 通过 `schema_bundle_pretty_json(...)` 拿到 CLI 对外输出的 JSON 文本
3. 解析 JSON 后检查：
   - `planner_context_packet.type == "object"`
   - `planner_context_packet.properties` 里存在 `memory_packet`、`control_plane_budget`、`dominant_resume_stop_reason`
   - `session_compaction.type == "object"`
   - `session_compaction.properties` 里存在 `summary`、`memory_packet`、`active_events_from_seq`

## 关键知识

CLI 层测试和 `protocol` 层测试的职责不一样。

`protocol` 更像“定义者”，负责导出 schema bundle；CLI 更像“展示者”，负责把 bundle 变成稳定的字符串输出。即使底层 schema 还在，CLI 这层如果序列化路径出了偏差，外部消费者看到的仍然是坏结果。

所以这里要测“输出 JSON 里能不能直接看见对象和属性”，而不只是测内部 Rust 值。

## 补充知识

`serde_json::Value` 很适合做这种窄可见性测试。

原因是它不要求测试去依赖某个具体 Rust struct 的内部实现，只关心最终 JSON 结构。对 CLI 这种文本边界来说，这类断言通常比直接比较整段 pretty-json 字符串更稳，也更能说明问题到底出在哪一层。

## 验证

本次至少运行了：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_output_is_stable_json_object
cargo test -p xagents-cli schema_bundle_pretty_json_exposes_schema_object_properties
cargo fmt --check
```

## 未覆盖项

这次没有去扩 `protocol` crate 的 schema 生成逻辑，也没有继续把所有 bundle 条目都补成对象级可见性测试。

如果后面要继续收口，下一批更自然的是：

- `tool_result`
- `execution_event`

也做同类的 CLI 可见性断言。
