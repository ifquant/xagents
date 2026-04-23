# 0407 Remove Schema Value Middle Helpers

本次提交移除了 `SchemaBundleContractEntry` 上两个中间层 helper：

- `variant_schema()`
- `object_schema()`

## 为什么做这片

前几轮一直在做同一件事：把 schema bundle contract 的公共接口压到真正有语义密度的那一层。

到了这一轮，`variant_schema()` 和 `object_schema()` 已经很明显属于“中转 helper”：

- `variant_schema()` 只是 `is_variant()` 成立时返回 `schema(...)`
- `object_schema()` 只是 `!is_variant()` 时返回 `schema(...)`

它们本身不做额外解析，也不压缩更高层语义。

真正有独立价值的其实是：

- `variant_schema_variants(...)`
- `variant_schema_properties(...)`
- `object_schema_properties(...)`
- `object_schema_type(...)`
- `object_schema_definition(...)`

所以这次直接把中间层拿掉，让更高层 helper 直接基于 `schema(...)` 和 shape 谓词工作。

## 改了什么

### 1. 删除 `variant_schema()`

原来：

```rust
entry.variant_schema(bundle)
```

只是“如果是 variant，就返回顶层 schema value”。

现在这层删除后，`variant_schema_variants(...)` 直接改成：

```rust
self.is_variant()
    .then_some(self.schema(bundle))?
```

也就是在真正需要的时候再取 schema value，不再经过单独中转函数。

### 2. 删除 `object_schema()`

同理，`object_schema()` 原来也是 object 侧的中间层。

删除之后：

- `object_schema_properties(...)`
- `object_schema_type(...)`
- `object_schema_definition(...)`

都直接从：

```rust
(!self.is_variant()).then_some(self.schema(bundle))?
```

开始继续解析。

### 3. protocol 测试同步切到更贴近真实语义的断言

这片之后，协议测试里不再断言：

- `variant_schema(...).is_some()`
- `object_schema(...).is_some()`

而是改成更贴近实际消费的检查：

- variant 侧断言 `variant_schema_variants(...)` 存在
- object 侧断言 `object_schema_type(...)` 存在

这样测试覆盖的也不再是“中间层 helper 还活着”，而是“真正被外界使用的接口还成立”。

## 结果

这片之后，entry API 更集中在两类东西上：

1. 基础入口：`schema(...)`
2. 真正带语义压缩的高层 helper：`...properties(...)` / `...type(...)` / `...definitions(...)`

中间那层“只负责把 schema value 挡一下”的 helper 被删掉了，接口层次更扁平。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

做 API 收口时，可以把 helper 粗分成三类：

1. 基础入口
2. 中间转发层
3. 高层语义接口

通常最该删的是第 2 类。  
因为它既没有基础入口那么必要，也没有高层语义接口那么有信息量，只会让调用层次越来越深。
