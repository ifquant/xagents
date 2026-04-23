# 0398 derive schema dispatch from contract entry

这次提交把 `SchemaBundleContractEntry::schema(...)` 里的字符串分发 `match` 也收掉了。

到上一轮为止，schema contract 的主要注册信息已经都收回到了 `SCHEMA_BUNDLE_CONTRACT`：

- 条目集合来自 contract 表
- 名字查找来自 contract 表
- shape 分组来自 contract 表
- 关联常量也只是 contract 表的命名视图

但 `schema(...)` 这层还残留着一份重复定义：它会拿 `entry.key` 再做一次字符串 `match`，把：

- `"execution_event"` 映射到 `bundle.execution_event`
- `"planner_context_packet"` 映射到 `bundle.planner_context_packet`
- 其余四个同理

这意味着 contract 表虽然已经是主事实源，但 schema 分发这层仍然在维护第二份 key-to-field 对照表。

这次改动把这层也收了：

1. 给 `SchemaBundleContractEntry` 增加私有的 `schema_accessor`
2. `SCHEMA_BUNDLE_CONTRACT` 每个条目在定义时直接带上对应 accessor
3. `entry.schema(&bundle)` 只做一件事：调用 entry 自己携带的 accessor

这样之后，一个 contract entry 真正同时拥有了：

- key 名字
- shape
- schema 分发能力

不再需要再根据 key 去做第二次字符串匹配。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
