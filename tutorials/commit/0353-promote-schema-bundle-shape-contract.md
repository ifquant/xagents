# 背景

前面的几片已经把 schema bundle 的多个事实逐步集中到了 `crates/protocol`：

- 顶层 key 常量
- object schema key 常量
- `SchemaBundle::schema(...)`
- `SchemaBundle::object_schema(...)`

但还有一层约定仍然比较分散：

- `execution_event` 是 `oneOf` variant schema
- 其他五个顶层 schema 是 `type = object`

这个规则虽然已经出现在 protocol 测试、CLI 测试、README 文档里，但它还没有被提升成一等 typed contract。于是每个消费面都得自己写一遍“如果是 `execution_event` 就查 `oneOf`，否则就查 `type = object`”。

# 主要目标

这次的目标是把“顶层 schema shape”本身也收口到协议层：

- 在 `crates/protocol` 中引入 `SchemaBundleShape`
- 让 `SchemaBundle::shape(key)` 成为顶层 shape 的唯一 typed 入口
- 让 `protocol` 和 `cli` 测试都消费这层 API

这样以后顶层 schema 不只是“有哪些 key”是共享事实，连“每个 key 应该长什么形状”也变成共享事实。

# 改动概览

本次改了两个源码文件：

- `crates/protocol/src/lib.rs`
- `crates/cli/src/main.rs`

并新增教程：

- `tutorials/commit/0353-promote-schema-bundle-shape-contract.md`

## `crates/protocol`

新增：

- `SchemaBundleShape::VariantOneOf`
- `SchemaBundleShape::Object`
- `SchemaBundle::shape(key)`

然后把已有逻辑进一步对齐到这层 API：

- `schema(...)` 先通过 `shape(...)` 做顶层 contract 判断
- `object_schema(...)` 也不再只靠 object-key 常量数组做二次判断，而是直接消费 typed shape
- 新增 `schema_bundle_shape_contract_matches_top_level_keys()` 测试
- 原来的 top-level shape 测试改成按 `SchemaBundle::shape(...)` 逐项验证

## `crates/cli`

CLI 的 `schema_bundle_pretty_json_preserves_top_level_schema_shapes()` 也同步改成：

- 遍历 `SCHEMA_BUNDLE_TOP_LEVEL_KEYS`
- 对每个 key 调 `SchemaBundle::shape(key)`
- 根据 typed shape 判断是检查 `oneOf` 还是检查 `type = object`

这意味着 CLI 不再自己维护“execution_event 是特殊项”的分支知识。

# 关键知识

## key 集合 contract 和 shape contract 是两层不同事实

很多时候工程里会先收口“有哪些 key”，但忽略“每个 key 的结构应该是什么”。这两层信息缺一不可：

- key 集合 contract：保证导出对象没有丢、没有多
- shape contract：保证每个对象仍然是预期结构，而不是静默漂成别的 schema 形态

这里把 shape contract 提升成 `SchemaBundleShape`，本质上是在让 schema bundle 从“只是若干 JSON value 的集合”，变成“带类型语义的协议对象”。

## typed contract 比注释约定更抗漂移

如果一条规则只存在于：

- README 文案
- 测试里的特判
- 人脑里的约定

那它迟早会漂。

但如果这条规则变成：

- `SchemaBundleShape`
- `SchemaBundle::shape(key)`

那么消费方只要继续复用协议 API，就会天然跟着协议层一起演进。这就是“把约定变成代码”的真正收益。

# 补充知识

## 为什么 `object_schema(...)` 仍然保留

这次引入 `shape(...)` 后，并没有删除 `object_schema(...)`。原因是两者职责不同：

- `shape(...)` 回答的是“这个 key 应该是什么 schema 形状”
- `object_schema(...)` 回答的是“如果它应该是 object schema，给我这个 object schema”

前者更偏协议元信息，后者更偏消费便利 API。两者并不冲突，反而是互补关系。

## 测试改成按 typed shape 分支，能降低未来改动面

现在 top-level shape 测试不再写死：

- `execution_event` 一条专门断言
- 其余五个 key 另一条循环

而是统一遍历 key，再由 `SchemaBundle::shape(key)` 决定断言类型。这样如果未来真的新增第三种顶层 shape，测试改动面会明显更集中。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

# 未覆盖项

这次没有改：

- schema bundle 的实际导出成员集合
- README 的文字说明
- `runtime / brains / session` 的行为逻辑

本片只是在 `protocol` 和 `cli` 两层，把“顶层 schema shape”正式提升成 typed contract。
