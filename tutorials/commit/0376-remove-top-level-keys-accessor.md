# 0376-remove-top-level-keys-accessor

这次提交继续做的是把 schema bundle 顶层 contract 的冗余入口再收掉一层。

前面我们已经做了两件关键事情：

1. 把顶层 key group 的事实来源收回到 `SCHEMA_BUNDLE_CONTRACT`
2. 把大部分 contract 守卫迁到 `entries()` / `entries_for_shape(...)` / `require_entry(...)`

在这个前提下，`top_level_keys()` 其实也开始失去独立价值。因为它做的事情已经非常简单：

```rust
SchemaBundle::entries().iter().map(|entry| entry.key).collect()
```

也就是说，它不再承载额外语义，只是在把 `entries()` 再包一层。

## 这次改了什么

这次直接删除了：

- `SchemaBundle::top_level_keys()`

然后把原先依赖它的 `protocol` / `cli` 守卫，统一改成直接从 `entries()` 派生顺序 key 列表。

这样顶层 contract 的访问就更明确了：

- 要完整 contract：`entries()`
- 要分 shape contract：`entries_for_shape(...)`
- 要单个稳定入口：`require_entry(...)`

不再额外保留一个“只是把 entry.key 再 collect 一遍”的 accessor。

## 为什么这片值得单独提交

因为这片不是简单删代码，而是在明确协议层的抽象重心。

如果继续保留 `top_level_keys()`，后续代码仍然可能沿着“先拿 key 列表”这条旧习惯长回去。删掉它之后，调用方就会更自然地站在 entry contract 这一层思考，而不是把 key list 当成第一入口。

## 这次验证

最小验证保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，接口“没有错误”并不等于“值得继续保留”。如果一个 accessor 已经不表达额外语义，只是把更核心入口再包一层，它往往就进入了可删除区间。

第二，重构后半段很重要的一步，就是把“还存在但已经不再是最好入口”的接口明确退休。这样后续维护者看到 API 面时，默认路径会更清晰。
