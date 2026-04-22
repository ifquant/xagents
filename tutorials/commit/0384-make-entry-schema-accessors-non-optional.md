# 0384: 把 entry 的 `schema()` / `schema_object()` 改成非可选

这次继续沿着 schema contract API 收口。

前面几轮已经把：

- contract registry 收到 `SchemaBundleContractEntry`
- key lookup 收到 `SchemaBundleKey`
- entry-scoped schema 访问收到 `SchemaBundleContractEntry`

但 entry 上还有两个接口保留了历史上的 `Option` 形状：

- `schema(&bundle) -> Option<&Value>`
- `schema_object(&bundle) -> Option<&Map<...>>`

## 为什么这两个 `Option` 已经过时了

现在的 `SchemaBundleContractEntry` 已经只会来自正式 contract registry：

- `SchemaBundleContractEntry::all()`
- `SchemaBundleKey::entry()`
- `SchemaBundleContractEntry::named(...)`

也就是说，只要拿到了 entry，本身就已经是合法条目，不存在“这个 entry 在 bundle 里找不到 schema”这种情况。

而顶层 schema bundle 的每个成员也都序列化成 JSON object，所以：

- `schema()` 不再需要 `Option`
- `schema_object()` 也不再需要 `Option`

## 这次改了什么

在 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 上把：

- `SchemaBundleContractEntry::schema(&bundle)`
- `SchemaBundleContractEntry::schema_object(&bundle)`

改成了非可选返回。

对应地：

- `schema()` 直接返回 `self.key.schema(bundle)`
- `schema_object()` 直接拿 object，并在异常情况下 `expect(...)`

## 调用面的变化

因为这两个入口现在是“contract 上保证成功”的访问，所以测试里的很多 `is_some()` 断言都可以删掉，直接调用即可。

例如：

- 以前：`assert!(entry.schema_object(&bundle).is_some())`
- 现在：`entry.schema_object(&bundle);`

这让测试表达更准确：它不是在检查一个业务分支，而是在要求 contract 不允许失败。

## 为什么只收这两个，不顺手把更多 `Option` 都删掉

因为像下面这些仍然有真实分支语义：

- `variant_schema(...)`
- `variant_schema_variants(...)`
- `object_schema(...)`
- `object_schema_properties(...)`

它们会受 entry shape 影响，所以保留 `Option` 是合理的。

这次只收掉已经没有信息量的那两层。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
