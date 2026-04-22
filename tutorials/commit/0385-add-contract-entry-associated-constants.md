# 0385: 给 `SchemaBundleContractEntry` 增加关联常量

这次继续沿着 schema contract 主语对齐做大粒度收口。

前面几轮已经让：

- key lookup 落在 `SchemaBundleKey`
- shape grouping 落在 `SchemaBundleShape`
- entry-scoped schema 访问落在 `SchemaBundleContractEntry`

但还有一类调用面仍然带着一层重复转换：

- `SchemaBundleKey::ToolResult.entry()`
- `SchemaBundleKey::ExecutionEvent.entry()`

这类写法没有错，但它表达的是“我先拿 key，再转成固定 entry”。如果调用面一开始要的就是那个固定 contract entry，本体应该直接可取。

## 这次改了什么

在 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 上给 `SchemaBundleContractEntry` 增加了 6 个关联常量：

- `EXECUTION_EVENT`
- `PLANNER_CONTEXT_PACKET`
- `SESSION_COMPACTION`
- `SESSION_SNAPSHOT`
- `TOOL_CALL`
- `TOOL_RESULT`

同时把：

- `SCHEMA_BUNDLE_CONTRACT`

改成直接由这些关联常量组成，而不是重复手写结构体字面量。

## 为什么这片值得做

因为它把“固定 contract entry”的主语明确收回到了 entry 自己。

现在三层主语更自然：

- 如果你要 key：用 `SchemaBundleKey`
- 如果你要 shape 分组：用 `SchemaBundleShape`
- 如果你要某个固定 contract entry：直接用 `SchemaBundleContractEntry::TOOL_RESULT`

这比一律先走 `SchemaBundleKey::... .entry()` 更准确。

## 调用面同步

这片把 `protocol` 和 `cli` 里那些本来就只是要固定 entry 的位置，都切到了关联常量：

- `SchemaBundleContractEntry::PLANNER_CONTEXT_PACKET`
- `SchemaBundleContractEntry::SESSION_COMPACTION`
- `SchemaBundleContractEntry::SESSION_SNAPSHOT`
- `SchemaBundleContractEntry::TOOL_CALL`
- `SchemaBundleContractEntry::TOOL_RESULT`
- `SchemaBundleContractEntry::EXECUTION_EVENT`

## 为什么不删 `SchemaBundleKey::entry()`

因为它仍然有价值。

当调用面手里已经持有一个 key，或者要从字符串解析到 key 再拿 entry 时，`key.entry()` 仍然是最自然的路径。  
这次做的不是替代 key，而是补齐 entry 自己作为固定常量主语的能力。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
