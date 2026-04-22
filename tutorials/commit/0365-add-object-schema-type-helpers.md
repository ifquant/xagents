# 0365-add-object-schema-type-helpers

这次提交继续沿着 `SchemaBundle` helper 主线做小步收口，不过目标比上一轮更窄：把 object schema 的 `type` 读取也提升成正式 API。

前面几轮已经把这些路径 helper 化了：

- 顶层 entry -> schema
- entry -> schema object
- object schema -> properties
- object schema -> definitions
- definition -> properties / enum

但还有一条很常见的读取链仍然散落在测试里：

```rust
bundle
    .object_schema("tool_call")
    .and_then(serde_json::Value::as_object)
    .and_then(|schema| schema.get("type"))
    .and_then(serde_json::Value::as_str)
```

以及 entry 视角下类似的变体。

这说明 schema contract 虽然已经有了 shape 分类，但调用方依然在自己做“object schema 的具体类型读取”。

## 这次改了什么

在 `crates/protocol/src/lib.rs` 里新增了：

- `object_schema_type(...)`
- `object_schema_type_for_entry(...)`

然后把 `protocol` 顶层 shape 守卫里对 object schema 的 `type = object` 断言，改成直接走这层 helper。

## 为什么这片值得单独提交

因为这片虽然小，但它继续维持了同一个方向：让调用方尽量不直接沿着 `serde_json::Value` 路径取字段，而是通过命名 helper 消费 contract。

这种收口的好处是：

1. 测试表达更直接，读者一眼能看出是在验证“schema type”，不是在读一段 JSON 导航代码。
2. 如果后面 schema 生成方式变化，`protocol` 可以集中调整 helper，而不是让多个测试点各自跟着改。

## 这次验证

最小验证仍然保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，很多看起来“只有一行”的 JSON 读取，也值得提 helper。标准不是代码长短，而是这条读取是否表达了一个稳定语义，比如“schema type”“definition enum”“variant properties”。

第二，helper 抽象层级要适中。这里没有直接做一个过大的“万能 schema inspector”，而是继续按真实重复路径一层层收口，这样 API 既明确，又不容易失控。
