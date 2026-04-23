# 0401 move shape consumption onto entry predicates

这次提交把 schema shape 的外部消费面从 `SchemaBundleShape` 枚举，收回到了 `SchemaBundleContractEntry` 自己的谓词方法上。

在当前这一轮之前，外部调用面仍然会直接依赖：

- `SchemaBundleShape::VariantOneOf`
- `SchemaBundleShape::Object`

然后再写 `match entry.shape()`。这类代码当然没错，但它说明 shape 仍然像一个需要跨 crate 暴露的“外部分类协议”。

可现在这条线已经收口到：

- 全量 contract：`SCHEMA_BUNDLE_CONTRACT`
- 分组 contract：`SCHEMA_BUNDLE_VARIANT_CONTRACT` / `SCHEMA_BUNDLE_OBJECT_CONTRACT`
- 条目消费：`SchemaBundleContractEntry` 自己的方法

在这个结构里，shape 更像是 entry 的内部标签，而不是调用方必须显式匹配的顶层类型。

所以这次改动做了三件事：

1. 给 `SchemaBundleContractEntry` 增加 `is_variant()` / `is_object()`
2. protocol / cli 的 shape 判断都改成走这两个谓词
3. `SchemaBundleShape` 降回协议层内部实现，不再从 `xagents-protocol` 对外暴露

这样之后，外部调用面只需要关心“这个 entry 是不是 variant / object”，而不需要再显式匹配内部标签枚举。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
