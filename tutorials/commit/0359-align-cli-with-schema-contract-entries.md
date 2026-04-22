# 背景

上一片已经把 schema bundle 的顶层协议提升成了 entry 视图：

- `SchemaBundleContractEntry`
- `SCHEMA_BUNDLE_CONTRACT`
- `SchemaBundle::entries()`

这意味着协议层现在已经能直接回答：

- 某个顶层 schema 的 key 是什么
- 它对应的 shape 是什么

但 `cli` 这边的消费还停留在旧组合方式：

- 先遍历 `top_level_keys()`
- 再用 `shape(key)` 做二次分流

或者：

- 分别遍历 top-level / variant / object 三组 keys

这本身已经比最早手写字符串列表好，但它还没有真正消费上一片新增的 “entry 视图”。

# 主要目标

这次的目标是让 `cli` 和 README 守卫也直接按 `SchemaBundle::entries()` 消费协议：

- top-level schema object 可见性测试按 entry 遍历
- top-level shape 守卫按 entry 遍历
- README 守卫按 entry 生成 top-level / variant / object 成员检查

这样消费层就不再需要自己把 `key + shape` 重新拼一遍。

# 改动概览

本次只改了一个源码文件：

- `crates/cli/src/main.rs`

并新增教程：

- `tutorials/commit/0359-align-cli-with-schema-contract-entries.md`

## `schema_bundle_pretty_json_exposes_all_top_level_schema_objects()`

之前写法是：

- `for key in SchemaBundle::top_level_keys()`
- `match SchemaBundle::shape(key)`

现在直接改成：

- `for entry in SchemaBundle::entries()`
- `match entry.shape`

这样测试不再临时拼接完整 contract，而是直接消费完整 contract entry。

## `schema_bundle_pretty_json_preserves_top_level_schema_shapes()`

这一条也同步切到 entry 视角：

- variant 分支走 `entry.key`
- object 分支走 `entry.key`
- 报错消息也直接引用 `entry.key`

这让“按 shape 做不同断言”的逻辑更自然地挂在协议条目上，而不是挂在二次查询结果上。

## `readme_documents_current_schema_bundle_contract()`

README 守卫之前虽然已经复用了协议 accessor，但还是分三步单独拼装：

- top-level keys
- variant keys
- object keys

现在也进一步对齐成 entry 视角：

- 顶层成员：`SchemaBundle::entries().iter().map(|entry| entry.key)`
- variant 成员：`entries().filter(|entry| entry.shape == VariantOneOf)`
- object 成员：`entries().filter(|entry| entry.shape == Object)`

这意味着 README 守卫和协议层共享的，已经不只是“几组字符串数组”，而是完整 contract 条目。

# 关键知识

## entry 视图的意义在于让消费层不再做“重新组装协议”

如果消费层总是要写：

1. 遍历 key
2. 再查 shape

那它其实仍然在自己重新组装协议事实。只不过这次组装所需的原料来自协议层而已。

而一旦直接遍历 entry：

- `entry.key`
- `entry.shape`

消费层就只是“读取协议”，不再“重建协议”。这是一种更彻底的收口。

## 测试代码也值得使用更高层协议视图

有时人会觉得测试里“拼一下没关系”。但这里测试本身就是 schema contract 的守卫面。

如果守卫面继续以较低层的方式消费协议，那么协议层新增的更高层视图就很难真正起作用。把测试也切到 entry 视角，才能证明这层协议抽象不是摆设，而是真的能被消费。

# 补充知识

## `entries()` 更适合未来扩展额外元信息

这次 `cli` 切到 entry 视角后，后面如果 `SchemaBundleContractEntry` 再增加其他字段，例如：

- 文档分组
- 用户展示标签
- 稳定性级别

CLI 和 README 守卫就更容易一起吃到这些新元信息，而不需要再新增更多平行 helper。

## “条目遍历”通常比“多组数组拼装”更接近真实领域模型

从领域建模角度看，一个顶层 schema contract 更像是一组条目：

- 每个条目有 key
- 每个条目有 shape

而不是三组互相关联的数组。把消费层切到 entry 视角，实际上是在让代码结构更贴近真实领域模型。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-cli
```

# 未覆盖项

这次没有改：

- `crates/protocol` 的协议定义
- README 文案本身
- `runtime / brains / session` 的行为逻辑

本片只是在 `cli` 侧把 schema bundle 的消费方式进一步对齐到上一片新增的 contract entry 视图。
