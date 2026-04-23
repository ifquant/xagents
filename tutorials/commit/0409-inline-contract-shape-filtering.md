# 0409 Inline Contract Shape Filtering

本次提交把测试里的两组 shape 过滤 helper 删掉了：

- `variant_contract_entries()`
- `object_contract_entries()`

## 为什么做这片

前几轮已经持续把 schema bundle contract 收口到唯一事实源：

- `SCHEMA_BUNDLE_CONTRACT`

在这个前提下，测试里还保留：

- `variant_contract_entries()`
- `object_contract_entries()`

其实已经只是把：

```rust
SCHEMA_BUNDLE_CONTRACT
    .iter()
    .copied()
    .filter(...)
```

再包一层命名函数。

这类 helper 的问题是，它们会让“过滤结果”看起来像另一组稳定实体，但其实并没有独立来源，还是总 contract 表的一个即时视图。

既然当前方向是继续减少这类镜像层，那测试里的这两层也应该一起拿掉。

## 改了什么

### 1. 删除 protocol 测试里的 shape 过滤 helper

从 `crates/protocol/src/lib.rs` 的测试模块里删除：

- `variant_contract_entries()`
- `object_contract_entries()`

相关断言改成直接在使用点写：

```rust
SCHEMA_BUNDLE_CONTRACT
    .iter()
    .copied()
    .filter(|entry| entry.is_variant())
```

或者：

```rust
SCHEMA_BUNDLE_CONTRACT
    .iter()
    .copied()
    .filter(|entry| !entry.is_variant())
```

这样能更明确地表达：这些都是从总表即时派生出来的结果。

### 2. 删除 cli 测试里的同类 helper

`crates/cli/src/main.rs` 里的 README 守卫原来也在走这两组 helper。现在也统一改成直接从 `SCHEMA_BUNDLE_CONTRACT` 过滤并映射字符串。

这样 `protocol` 和 `cli` 的测试消费方式再次对齐：

- 都直接围绕总 contract 表
- 都不再维护“按 shape 命名的第二层视图函数”

## 结果

这片之后，测试层次又少了一层：

- 总 contract 表仍然是唯一 registry
- variant/object 分组仍然存在，但只作为使用点上的即时过滤结果
- 不再额外保留给过滤结果命名的 helper

这类收口虽然不改行为，但能持续降低阅读时的“到底谁才是事实源”噪音。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

如果一个 helper 只是把“集合过滤”命名了一次，但没有：

1. 增加缓存
2. 增加复合业务语义
3. 隐藏复杂逻辑

那它往往更像“名字包装”，而不是值得长期保留的抽象层。  
测试代码里尤其要警惕这种 helper，因为它很容易把真实依赖关系遮住。
