# 0413 Prune Redundant Schema Contract Tests

本次提交继续收 protocol 里的重复测试面，删掉了两条已经被更强断言覆盖的 schema contract 测试。

## 为什么做这片

当前 `crates/protocol` 里和 schema bundle 顶层契约相关的测试已经不少了。随着前几轮不断收口，开始出现一种典型问题：

- 有些测试断言的事实，已经被另一条更强的测试完整覆盖

这类测试继续保留不会增加新的行为保护，只会增加维护噪音。

这次删掉的就是两条这种“弱覆盖被强覆盖”的测试。

## 改了什么

### 1. 删除 `schema_bundle_contains_all_exported_schemas`

这条测试原来只做两件事：

1. 每个顶层 entry 都能 `schema(...)`
2. 每个顶层 entry 都能转成 object

但当前已经有更强的测试在覆盖这些事实：

- `schema_bundle_lookup_helpers_follow_top_level_contract`
  它已经验证了 lookup 路径和 variant/object 分流
- `schema_bundle_exposes_expected_top_level_schema_shapes`
  它已经逐项验证：
  - variant 侧有 `oneOf`
  - object 侧 `type = object`

所以这条“都能取出来”的弱断言已经没有独立覆盖价值。

### 2. 删除 `schema_bundle_schema_exposes_all_exported_schema_properties`

这条测试原来只是断言：

- `SchemaBundle` 的 schema `properties` 至少包含所有导出 key

但仓库里已经有更强的：

```rust
schema_bundle_schema_has_expected_top_level_property_set
```

它验证的是“属性集合精确等于当前 contract 表”，覆盖面明显更强。

在这种情况下，“至少包含这些 key” 这条测试就是重复的弱版本，可以安全删掉。

## 结果

这片之后，schema contract 顶层测试更聚焦在真正有区分度的断言上：

- lookup 行为
- shape 行为
- 精确 key 集合
- required 集合
- 具体 object/variant 字段

而不再保留那些只验证弱子集事实的测试。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

删测试时，一个很有用的判断标准是：

如果测试 A 失败时，测试 B 一定也会失败，而且 B 的断言更严格，那么 A 往往就是冗余测试。

在这类情况下，保留更强那条，通常比两条都留着更清晰。
