# 0364-add-object-schema-definition-helpers

这次提交继续沿着 `SchemaBundle` helper 主线往下收口，不过目标从 object schema 的 `properties` / `definitions`，继续下探到 definition 内部。

前一轮我们已经补了：

- `object_schema_properties(...)`
- `object_schema_properties_for_entry(...)`
- `object_schema_definitions(...)`

这样 object schema 顶层字段和 definitions 容器都能统一访问了。但 `ToolError` / `ToolErrorKind` 这类 nested definition 测试里，仍然有重复的 JSON 路径：

```rust
definitions
    .get("ToolError")
    .and_then(|schema| schema.get("properties"))
    .and_then(serde_json::Value::as_object)
```

以及：

```rust
definitions
    .get("ToolErrorKind")
    .and_then(|schema| schema.get("enum"))
    .and_then(serde_json::Value::as_array)
```

这说明 `definitions` 虽然已经被 helper 化，但 definition 内部的稳定消费路径还没有。

## 这次改了什么

在 `crates/protocol/src/lib.rs` 里新增三类 helper：

- `object_schema_definition(...)`
- `object_schema_definition_properties(...)`
- `object_schema_definition_enum_values(...)`

然后把 `protocol` 和 `cli` 中关于 `tool_result` 的 nested definition 守卫都切到这层 helper。

这样调用方表达的意思就更直接了：

- 取 `tool_result` 的 `ToolError` definition 属性
- 取 `tool_result` 的 `ToolErrorKind` 枚举值

而不是每次都重新手拆一遍 JSON 路径。

## 为什么这片值得单独提交

因为 schema contract 收口的核心，不只是“把顶层 key 管起来”，而是逐层把稳定的读取路径提升成受约束 API。

如果 definition 内部访问还一直散落在测试里，后面一旦 schema 生成方式有轻微调整，就会在多个点同时破裂。把它们提成 helper 后，调用方依赖的是 contract，而不是实现细节导航链。

## 这次验证

仍然使用最小必要验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，schema 测试里最值得抽 helper 的，通常不是只出现一次的深路径，而是“跨 protocol 和 cli 两边都重复出现”的那类路径。因为这往往意味着它已经是事实上的公共契约。

第二，`enum` 也是协议的一部分。很多时候人只盯着字段名，但像 `ToolErrorKind` 这种枚举集合，如果没有专门 helper 和守卫，也很容易在重构里被静默改掉。
