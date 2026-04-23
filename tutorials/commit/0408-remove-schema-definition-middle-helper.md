# 0408 Remove Schema Definition Middle Helper

本次提交移除了 `SchemaBundleContractEntry::object_schema_definition(...)`，继续把 schema bundle entry 的公共接口压到真正有语义密度的那一层。

## 为什么做这片

前一轮已经把：

- `variant_schema()`
- `object_schema()`

这两个“schema value 中间层”拿掉了。

现在再往下看 object-definition 这一段，会发现：

```rust
object_schema_definition(...)
```

本身也已经只是在做一件中转工作：

1. 先拿 object schema
2. 再进 `definitions`
3. 再按名字取某个 definition object

真正被调用方需要的，其实是更高层的两个结果：

- `object_schema_definition_properties(...)`
- `object_schema_definition_enum_values(...)`

所以这层“先给你 definition object，再让你继续往下拿”的公共 helper，也可以继续收掉。

## 改了什么

### 1. 删除 `object_schema_definition(...)`

从 `crates/protocol/src/lib.rs` 删除：

```rust
pub fn object_schema_definition(...)
```

它不再作为公共中间层存在。

### 2. definition 相关高层 helper 直接从 object schema 往下取

现在这两个 helper：

- `object_schema_definition_properties(...)`
- `object_schema_definition_enum_values(...)`

都直接从：

```rust
(!self.is_variant())
    .then_some(self.schema(bundle))?
    .get("definitions")
    ...
```

一路继续取到目标 definition，再继续取：

- `properties`
- `enum`

也就是说：

- 基础入口还是 `schema(...)`
- 高层 helper 直接走到最终需要的结构
- 中间不再暴露一个单独的 definition-object helper

## 结果

这片之后，object definition 这一侧的 API 层次更扁平了：

- 不再先暴露“definition object”
- 直接暴露调用方实际要用的 definition properties / enum values

这和前几片的方向是一致的：删掉只承担中转作用、但不增加语义压缩的公共方法。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

如果一个 helper 只是在“公共入口”和“最终结果”之间，额外暴露一个中间树节点，那通常要问一句：

这个中间节点，调用方真的会独立复用吗？

如果不会，它往往更适合被内联进最终 helper 里，而不是长期保留成公共 API。
