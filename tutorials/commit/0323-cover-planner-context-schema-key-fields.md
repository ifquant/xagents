# 背景

上一片已经把 `PlannerContextPacket` 正式加入 schema bundle，解决了“这个对象根本不在导出协议里”的问题。

但只校验顶层 key 还不够。后面如果有人改 schema 导出逻辑，把 `PlannerContextPacket` 里的关键字段漏掉，顶层 `planner_context_packet` 这个 key 仍然存在，测试却不会报警。

# 主要目标

补一条更细的 protocol 测试，锁住 `PlannerContextPacket` schema 里最关键的几个字段。

# 改动概览

这次只改了两处：

- `crates/protocol/src/lib.rs`
- `tutorials/commit/0323-cover-planner-context-schema-key-fields.md`

新增测试 `planner_context_packet_schema_exposes_resume_and_budget_fields()`，直接检查导出的 `planner_context_packet` schema 的 `properties`，确保至少还包含这些关键字段：

- `request`
- `observation`
- `memory_packet`
- `control_plane_budget`
- `dominant_resume_stop_reason`
- `resumed_append_state`

# 关键知识

这里锁的是“协议对象的内部可见性”，不是运行时行为。

顶层 bundle key 只说明“导出了这个对象”；
内部字段断言才说明“导出的还是我们真正依赖的那个对象”。

# 补充知识

schema 回归里有一种很常见的退化：外层名字没变，但内部字段因为重构、derive 变化或 bundle 裁剪悄悄消失。对外部工具、回放脚本和文档来说，这种回归和“整个对象没导出”一样致命，所以要单独锁。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续把 `PlannerContextPacket` 的所有子字段都逐一锁死，只选了 resume/budget 相关的高价值字段，先把最容易影响下游消费的协议面固定下来。
