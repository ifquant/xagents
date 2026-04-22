# 背景

前几片已经把 `PlannerContextPacket`、`SessionCompaction`、`SessionSnapshot`、`ToolCall` 补成了字段级 schema 契约测试。

schema bundle 里另一类高频基础对象是 `ToolResult`。它虽然结构不复杂，但所有工具执行结果的回放、审计和外部消费都会直接依赖它。

# 主要目标

补一条 protocol 测试，锁住 `ToolResult` schema 的结果关键字段。

# 改动概览

这次只改了两处：

- `crates/protocol/src/lib.rs`
- `tutorials/commit/0328-cover-tool-result-schema-key-fields.md`

新增测试 `tool_result_schema_exposes_result_fields()`，直接检查导出的 `tool_result` schema `properties`，确认至少仍包含：

- `success`
- `output`
- `error`

# 关键知识

`ToolResult` 的字段很少，但它承载的是“工具到底成功了没有、输出了什么、为什么失败”这三层最基本的协议语义。

如果这些字段中的任何一个漂掉：

- 调用结果无法稳定区分成功还是失败
- 输出内容无法被 replay 或外部系统读取
- 错误信息无法被后续诊断和聚合消费

# 补充知识

字段级 schema 测试的价值，不在于它复杂，而在于它能把“对象名字还在，但对象内部契约已经悄悄变了”的风险拦在最前面。

像 `ToolResult` 这种基础协议对象，越应该尽早锁住核心字段，而不是等下游回放或查询坏掉后再反查。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
```

# 未覆盖项

这次没有继续锁 `ToolResult.error` 内部子字段，只先覆盖结果对象本身最核心的三项字段。
