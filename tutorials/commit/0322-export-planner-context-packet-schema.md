# 背景

前面已经把 `PlannerContextPacket` 变成 planner/runtime 的真实 typed 输入，而且还补了多层 legacy 兼容测试。

但 schema bundle 之前只显式导出了 `ExecutionEvent`、`ToolCall`、`ToolResult`、`SessionSnapshot` 和 `SessionCompaction`，还没有把 `PlannerContextPacket` 当作一等协议对象暴露出去。

# 主要目标

把 `PlannerContextPacket` 加入 protocol schema bundle，并同步 CLI 和 README 的稳定输出说明。

# 改动概览

这次改了四处：

- `crates/protocol/src/lib.rs`
- `crates/cli/src/main.rs`
- `README.md`
- `tutorials/commit/0322-export-planner-context-packet-schema.md`

具体变化：

1. `SchemaBundle` 新增 `planner_context_packet`
2. `export_schema_bundle()` 正式导出 `PlannerContextPacket` 的 JSON Schema
3. CLI 的 schema pretty-json 稳定性测试同步更新 key 列表
4. README 的 schema bundle 说明补上这个新顶层 key

# 关键知识

`PlannerContextPacket` 不是内部临时结构，它已经是：

- planner 的真实输入
- replay / 审计的重要对象
- resumed policy 的 typed 载体

既然它已经是一等协议面，schema bundle 也应该显式导出它，而不是让下游自己从源码推断。

# 补充知识

把 schema 暴露成正式 bundle 的价值，不只是“方便看字段”。更重要的是它把协议对象从“代码里存在”提升成“对外可引用、可校验、可稳定测试”的契约面。这样 CLI、文档、外部工具和回放脚本才能围绕同一个对象说话。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli schema_bundle_pretty_json_output_is_stable_json_object
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续扩更多 schema 导出项，也没有改 planner/runtime 行为；只把已经成为主协议面的 `PlannerContextPacket` 正式接进 schema bundle。
