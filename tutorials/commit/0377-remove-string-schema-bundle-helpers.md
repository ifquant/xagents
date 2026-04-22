# 0377: 删除 `SchemaBundle` 的 string-based helper

这次继续沿着 schema bundle contract 收口。

前面几轮已经把主调用面基本迁到了：

- `SchemaBundle::entries()`
- `SchemaBundle::require_entry(...)`
- `..._for_entry(...)`

但 `crates/protocol/src/lib.rs` 里还留着一整组旧的 key-string helper，例如：

- `schema(key)`
- `variant_schema(key)`
- `variant_schema_variants(key)`
- `variant_schema_properties(key, variant_name)`
- `object_schema(key)`
- `object_schema_properties(key)`
- `object_schema_type(key)`
- `object_schema_definition(...)`

这些 helper 的问题不是“功能错了”，而是它们已经退出主路径，却还让 API 表面看起来像有两套并行访问模型：

1. 一套是 entry-based contract
2. 一套是 string-based lookup

当调用方已经站在 contract entry 语义上时，再退回字符串 key，会把刚收口好的语义层级重新打散。

## 这次改了什么

这次把剩余的 string-based helper 全部删掉，只保留 entry-based 入口：

- `schema_for_entry(...)`
- `variant_schema_for_entry(...)`
- `variant_schema_variants_for_entry(...)`
- `variant_schema_properties_for_entry(...)`
- `object_schema_for_entry(...)`
- `object_schema_properties_for_entry(...)`
- `object_schema_type_for_entry(...)`
- `object_schema_definition_for_entry(...)`
- `object_schema_definition_properties_for_entry(...)`
- `object_schema_definition_enum_values_for_entry(...)`

同时把这些 entry helper 改成直接在 entry 语义上工作，不再内部先退回 `entry.key` 再去调旧 string helper。

## 为什么这片值得单独收

因为这不是简单删几个函数名，而是在明确协议层的消费边界：

- contract 是 `SchemaBundleContractEntry`
- lookup 也应该围绕 entry 展开
- key string 只应该作为 contract 的字段存在，而不应该继续作为公共访问主语

这样后面如果还要继续加 contract metadata，调用方不会再卡在“先拿 entry，再退回 key，再重新推断 shape”这类反向流上。

## 对测试的影响

`protocol` 的负向守卫也同步收口了：

- 不再断言 `bundle.schema("missing_schema").is_none()`
- 不再断言 `SchemaBundle::shape("missing_schema") == None`

现在缺失路径直接由：

- `SchemaBundle::entry("missing_schema") == None`

来表达，语义更直接。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
