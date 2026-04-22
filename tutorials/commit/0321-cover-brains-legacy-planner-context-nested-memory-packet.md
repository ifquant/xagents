# 背景

前两片已经分别在 `session` 和 `runtime` 锁住了“旧版 compaction 带旧版嵌套 `memory_packet`”的恢复链路。

但对 built-in planner 来说，还差最后一个边界：`PlannerContextPacket` 反序列化。如果 packet 因为内层旧 schema 失败，planner 就会退回把整段 JSON 当普通字符串处理，typed observation 路由也会一起失效。

# 主要目标

补一条 `crates/brains` 的测试，确认带旧版 nested `memory_packet` 的 `PlannerContextPacket` 原始 JSON 仍能被 planner 正常解析和路由。

# 改动概览

这次只改了两处：

- `crates/brains/src/lib.rs`
- `tutorials/commit/0321-cover-brains-legacy-planner-context-nested-memory-packet.md`

新增测试 `planner_route_accepts_context_packet_with_nested_legacy_memory_packet()`，它会：

1. 直接手工构造一个 `PlannerContextPacket` JSON
2. 让 `memory_packet` 只包含旧版字段
3. observation 仍使用 typed `Timeout`
4. 把整个 JSON 原文喂给 built-in planner

然后断言 planner 仍然按 timeout observation 走 model follow-up 路由，而不是因为 packet 解析失败退回普通文本分支。

# 关键知识

这里测的重点不是 `memory_packet` 的业务语义，而是“嵌套旧 schema 不会把整个 planner packet 的结构化解析打断”。

对 planner 来说，这一点很关键，因为它大量依赖：

- typed observation
- top-level resumed signals
- budget fields

只要 packet parse 失败，这些 typed 信号就全都会丢掉。

# 补充知识

很多兼容问题不是字段本身坏掉，而是“一个嵌套对象反序列化失败，拖着整个外层 packet 一起失败”。这种问题在 source-reading 时不容易看出来，因为业务逻辑本身完全没改，但 route 行为会突然退化成 string fallback。

# 验证

本次验证命令：

```bash
cargo test -p xagents-brains planner_route_accepts_context_packet_with_nested_legacy_memory_packet
cargo fmt --check
cargo test -p xagents-brains --lib
```

# 未覆盖项

这次没有继续扩 planner 对 legacy `memory_packet` 内容的直接消费，因为当前 built-in planner 主要消费的是 observation 和 resumed typed signals；这里只锁 packet 级结构化解析不被旧 nested schema 打断。
