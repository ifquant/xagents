# 0382: 把 bundle 顶层 schema 分发收回到 `SchemaBundleKey`

这次继续沿着 schema contract 主语对齐往前推。

前一片已经把 entry-scoped schema 访问收回到了 `SchemaBundleContractEntry`，但还有一层薄派发还留在 `SchemaBundle`：

- `SchemaBundle::schema_for_entry(...)`

它做的事情其实很单纯，就是看 entry 对应哪个顶层 key，然后返回 bundle 上对应的字段。

## 为什么这层还不够对齐

因为“这个 key 在 bundle 上对应哪个 schema 字段”这件事，本质上是 key 自己最清楚，而不是 entry，也不是 bundle。

换句话说：

- `SchemaBundle` 负责装数据
- `SchemaBundleKey` 负责知道自己映射到哪块数据

如果这层还留在 `SchemaBundle`，那 contract API 会停在一种半收口状态。

## 这次改了什么

在 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 上给 `SchemaBundleKey` 增加：

- `schema(&bundle)`

现在它会直接把 typed key 映射到 bundle 上的具体字段：

- `ExecutionEvent -> bundle.execution_event`
- `PlannerContextPacket -> bundle.planner_context_packet`
- `ToolCall -> bundle.tool_call`
- `ToolResult -> bundle.tool_result`
- `SessionSnapshot -> bundle.session_snapshot`
- `SessionCompaction -> bundle.session_compaction`

随后把 `SchemaBundleContractEntry::schema(&bundle)` 改成直接委托给：

- `self.key.schema(bundle)`

并删除已经退化成薄封装的：

- `SchemaBundle::schema_for_entry(...)`

## 这片之后的主语更清楚

现在三层职责更顺了：

- `SchemaBundleKey` 负责顶层字段映射
- `SchemaBundleContractEntry` 负责 entry 作用域的 schema 读取
- `SchemaBundle` 只负责承载导出的 schema 数据本身

这比原来 bundle 继续保存一层 `schema_for_entry(...)` 更自然。

## 为什么这片可以单独提交

因为它是纯 contract API 收口：

- 没有改 schema 内容
- 没有改 CLI 输出
- 没有改 README

只是在类型层把“谁负责顶层字段分发”这件事进一步对齐。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
