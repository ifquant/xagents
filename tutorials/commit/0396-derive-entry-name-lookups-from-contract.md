# 0396 derive entry name lookups from contract

这次提交把 `SchemaBundleContractEntry::named(...)` 也收回到了 `SCHEMA_BUNDLE_CONTRACT` 这张单一事实表上。

在前面的几轮里，schema contract 的主要重复层已经被逐步拿掉了：

- `all()` 包装层没了
- `SchemaBundleKey` 中间层没了
- `key` / `shape` 字段也已经私有化

但 `named(...)` 还保留着一份手写的六分支字符串匹配。功能上当然没问题，不过它有一个很明显的缺点：

- `SCHEMA_BUNDLE_CONTRACT` 已经定义了真实 contract
- `named(...)` 又手抄了一份同样的名字集合

这意味着以后如果顶层 contract 再变，`named(...)` 这层也要单独跟着改，重复维护成本又回来了。

所以这次改动做得很直接：

- `SchemaBundleContractEntry::named(...)` 不再手写 `match`
- 而是直接从 `SCHEMA_BUNDLE_CONTRACT` 里遍历查找

这样之后，名字解析也回到了同一个事实源上：

- 想遍历：直接看 `SCHEMA_BUNDLE_CONTRACT`
- 想按名字查：也是从 `SCHEMA_BUNDLE_CONTRACT` 查

这让 contract 注册表和名字解析真正对齐了，不再存在第二份隐式注册表。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
