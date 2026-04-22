# 0362-add-entry-schema-object-helpers

这次提交继续沿着 `SchemaBundleContractEntry` 主线收口，不过目标不再只是“用 entry 找到 schema”，而是进一步让调用方直接拿到自己真正需要的那一层节点。

前一轮我们已经有了：

- `schema_for_entry(...)`
- `variant_schema_for_entry(...)`
- `object_schema_for_entry(...)`

这解决了“不要先把 entry 降级成 key 再查 schema”这个问题。但测试里仍然有一层重复动作：

1. 先用 entry 找到 schema
2. 再手动 `.as_object()`
3. 如果是 variant schema，再继续手动进 `oneOf`

这说明 contract 虽然已经收口到 entry 视角，但消费路径还没有完全收口。

## 这次改了什么

在 `crates/protocol/src/lib.rs` 里新增两类 entry 级 helper：

- `schema_object_for_entry(...)`
- `variant_schema_variants_for_entry(...)`

这样调用方不需要再自己写：

```rust
bundle
    .schema_for_entry(entry)
    .and_then(serde_json::Value::as_object)
```

或者：

```rust
bundle.variant_schema_variants(entry.key)
```

而是直接明确表达：

- “我要这个 entry 对应的 schema object”
- “我要这个 variant entry 的 oneOf variants”

然后把 `protocol` 和 `cli` 里针对顶层 shape 的守卫测试改成直接消费这些 helper。

## 为什么这片值得单独提交

因为它在继续做一件一致的事：把 schema bundle 的顶层契约从“字符串 key + JSON 手拆”推进到“typed entry + 受约束 helper”。

这种小步收口有两个实际价值：

1. 以后如果 `SchemaBundle` 的内部 JSON 形状要调整，调用方更少直接依赖细节路径。
2. `protocol` 自己先把消费入口整理干净，`cli` 和文档守卫就能复用，不容易各自长出平行逻辑。

## 这次验证

用了三条最小必要验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，`serde_json::Value` 的读取如果在很多地方重复出现相同路径，通常就是一个信号：这条 JSON 路径已经值得提升成命名 helper。否则之后每个调用点都要重复维护“先取字段、再转 object、再断言 shape”。

第二，测试里减少重复 JSON 路径，并不只是“代码更好看”。它还能减少未来 schema 微调时的误报面。你更希望只改一个 helper，而不是在十几个测试里分别改同一条访问链。
