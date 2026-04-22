# 背景

前几片已经把 `PlannerContextPacket`、`SessionCompaction`、`SessionSnapshot` 的关键 schema 字段补成字段级契约测试。

schema bundle 里还剩一类高频对象没有这种保护：`ToolCall`。这是执行链里最基础的协议对象之一，所有工具调用回放、审计和外部检查都会直接碰到它。

# 主要目标

补一条 protocol 测试，锁住 `ToolCall` schema 的调用关键字段。

# 改动概览

这次只改了两处：

- `crates/protocol/src/lib.rs`
- `tutorials/commit/0326-cover-tool-call-schema-key-fields.md`

新增测试 `tool_call_schema_exposes_invocation_fields()`，直接检查导出的 `tool_call` schema `properties`，确认至少仍包含：

- `id`
- `tool_name`
- `arguments`
- `requested_by`

# 关键知识

`ToolCall` 的 schema 契约很基础，但不能因为基础就省略字段级保护。

如果这些字段中的任何一个漂掉：

- replay 无法稳定识别具体调用
- 审计无法知道调用的工具名
- 外部工具难以还原调用参数
- 调用归属也会丢失

# 补充知识

在协议测试里，最应该优先锁的往往不是“最复杂的对象”，而是“最常经过、最基础的对象”。因为这些对象一旦变形，影响面会非常大，而且问题通常会扩散到很多下游路径才被发现。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续锁 `ToolCall` 的子类型细节，只先覆盖调用最核心的四个字段。
