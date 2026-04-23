# 0397 derive entry constants from contract

这次提交把 `SchemaBundleContractEntry::*` 这六个关联常量，也收回到了 `SCHEMA_BUNDLE_CONTRACT` 这张单一事实表上。

在上一轮之前，schema contract 这一层还保留着一个重复定义：

- 一份是 `SCHEMA_BUNDLE_CONTRACT`
- 一份是六个 `SchemaBundleContractEntry::*` 常量本体

虽然两边内容一致，但这依然意味着“同一个 contract 被写了两次”。前面已经把：

- `named(...)`
- 全量遍历
- shape 分组

都收回到了 `SCHEMA_BUNDLE_CONTRACT`，那这六个关联常量也应该跟着回源。

这次改动的做法是：

1. 把 `SCHEMA_BUNDLE_CONTRACT` 改回真正的字面量源头
2. `SchemaBundleContractEntry::EXECUTION_EVENT` 之类的关联常量，改成直接引用 `SCHEMA_BUNDLE_CONTRACT` 对应下标

这样之后，语义层次更清楚：

- 真正的注册表只有一份：`SCHEMA_BUNDLE_CONTRACT`
- 关联常量只是这张表的命名视图

这比同时维护“字面量常量 + 常量表聚合”更稳，因为以后 contract 真要调整，源头只有一个。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
