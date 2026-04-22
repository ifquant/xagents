# 背景

上一片已经把 schema bundle 的顶层 shape 收口成了 typed contract：

- `SchemaBundleShape`
- `SchemaBundle::shape(key)`

代码层已经知道：

- 哪些顶层 schema 是 `VariantOneOf`
- 哪些顶层 schema 是 `Object`

但 README 和 README 守卫仍然不够对称。文档里还是把 variant shape 写成一条特殊句子：

- `` `execution_event` 暴露 `oneOf` variant schema ``

然后把 object shape 写成一个成员列表。这样虽然不算错，但它仍然在暗示“variant shape 是个特例说明，而不是和 object shape 平级的一类契约”。

# 主要目标

这次的目标是把 shape contract 的文档和守卫也收成对称结构：

- protocol 补出 `SCHEMA_BUNDLE_VARIANT_SCHEMA_KEYS`
- README 改成“variant 一组 + object 一组”两段显式成员列表
- CLI 的 README 守卫也改成分别按两组常量校验

这样一来，shape contract 在代码、测试、文档三个面上都变成了同一套分类结构。

# 改动概览

本次改了三个文件：

- `crates/protocol/src/lib.rs`
- `crates/cli/src/main.rs`
- `README.md`

并新增教程：

- `tutorials/commit/0354-symmetrize-schema-shape-contract-docs.md`

## `crates/protocol`

新增：

- `SCHEMA_BUNDLE_VARIANT_SCHEMA_KEYS`

当前只有一个成员：

- `execution_event`

但它的意义不是“少写一个字符串”，而是把 variant-shape 这组成员也提升成协议层的一等集合。

同时 `SchemaBundle::shape(key)` 也改成直接基于：

- `SCHEMA_BUNDLE_VARIANT_SCHEMA_KEYS`
- `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS`

做分类，不再自己再写一遍硬编码 `match` 列表。`schema_bundle_shape_contract_matches_top_level_keys()` 也同步改成同时验证 variant/object 两组集合。

## `README`

README 现在把 shape section 写成了两段对称结构：

1. 以下顶层 schema 暴露 `oneOf` variant schema：
   - `execution_event`
2. 以下顶层 schema 都保持 `type = object`：
   - `planner_context_packet`
   - `tool_call`
   - `tool_result`
   - `session_snapshot`
   - `session_compaction`

这样读者不需要再从一句特殊描述里推断 variant-shape 成员是谁。

## `crates/cli`

`readme_documents_current_schema_bundle_contract()` 也同步改成：

- 用 `SCHEMA_BUNDLE_VARIANT_SCHEMA_KEYS` 校验 README 的 variant-shape section
- 用 `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS` 校验 README 的 object-shape section

这意味着 README 守卫不再自己硬编码 `execution_event`。

# 关键知识

## “只有一个成员”也值得单独建集合

很多人看到 variant-shape 目前只有 `execution_event` 一个成员，会觉得没必要单独建常量。

但这里建集合的重点不是当前数量，而是 **契约结构**：

- 顶层 key 是一组
- variant-shape key 是一组
- object-shape key 是一组

一旦结构被建好，后面无论这组是 1 个、2 个还是更多，消费方都已经有稳定入口，不需要再把“唯一成员特判”散落到不同地方。

## 对称表达比“一个特例 + 一个泛化”更稳定

“一个特例 + 一个其余全部”的写法很常见，但长期维护时会有两个问题：

1. 阅读上不直观，后来者得先推断“特例是谁”
2. 演进上不稳定，一旦以后再新增第二个 variant-shape schema，原来的文档和守卫就都得重写

而对称写成两组成员列表，本质上是在提前为未来演进留接口。

# 补充知识

## 单一事实来源不只是减少重复，还能减少语义漂移

这次最重要的不是“README 也复用了常量”，而是：

- protocol 决定分类
- cli 守卫按分类检查
- README 明确展示分类

也就是说，协议层既是代码的事实来源，也是文档结构的事实来源。这样后面修改 shape contract 时，语义更不容易在“代码对了、README 还停留在旧表达”这种地方漂掉。

## README 守卫最好检查 section 语义，不只是成员名

这次 CLI 测试没有只检查成员名，还会检查：

- `以下顶层 schema 暴露 \`oneOf\` variant schema：`
- `以下顶层 schema 都保持 \`type = object\`：`

这是因为单纯校验成员名还不够，成员有可能出现在 README 其他位置；只有连 section 语义一起校验，才能更接近真正的文档契约。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

# 未覆盖项

这次没有改：

- schema bundle 的实际导出内容
- `xagents-cli schema` 的输出格式
- `runtime / brains / session` 的行为逻辑

本片只是把 shape contract 的文档表达和守卫方式进一步对称化、集中化。
