# 0402 Remove Schema Bundle Shape Group Constants

本次提交移除了 `crates/protocol` 里 `SCHEMA_BUNDLE_VARIANT_CONTRACT` 和 `SCHEMA_BUNDLE_OBJECT_CONTRACT` 这两组分组常量。

## 为什么做

前几轮已经把 schema bundle 的主契约收口到了 `SCHEMA_BUNDLE_CONTRACT + SchemaBundleContractEntry`。这时再保留：

- 一张总 contract 表
- 一张 variant 子表
- 一张 object 子表

就会重新产生三份并行注册信息。虽然这两张子表现在还是从总表拷出来的，但它们依然是额外 API，也会让后续读代码的人误以为“分组常量也是一等事实源”。

这片的目标很简单：继续坚持单一事实源，让 shape 分组只从总 contract 表按 entry 谓词派生。

## 改了什么

### 1. 删除 protocol 里的 shape 分组常量

从 `crates/protocol/src/lib.rs` 删除：

- `SCHEMA_BUNDLE_VARIANT_CONTRACT`
- `SCHEMA_BUNDLE_OBJECT_CONTRACT`

保留的事实源只有：

- `SCHEMA_BUNDLE_CONTRACT`
- `SchemaBundleContractEntry::is_variant()`
- `SchemaBundleContractEntry::is_object()`

也就是说，之后如果你想拿到 variant/object 分组，不再去拿第二张静态表，而是从总表过滤。

### 2. protocol 测试改为本地按谓词派生

在 protocol 测试模块里补了两个局部 helper：

- `variant_contract_entries()`
- `object_contract_entries()`

它们都只是从 `SCHEMA_BUNDLE_CONTRACT` 做过滤，然后供测试断言复用。这样测试仍然保留“按分组检查”的表达力，但协议层不再额外公开那两张子表。

### 3. cli 守卫同步切到同一条派生路径

`crates/cli/src/main.rs` 里的 README/schema 守卫原先也直接读取那两张子表。现在改成在测试模块里同样通过：

- `entry.is_variant()`
- `entry.is_object()`

从 `SCHEMA_BUNDLE_CONTRACT` 现算分组。

这样 `protocol` 和 `cli` 的消费方式再次统一：

- 运行时/测试都只认总 contract 表
- shape 分组属于派生结果，不再是第二份注册表

## 结果

这片之后，schema bundle contract 的结构更干净了：

- 总 contract 表是唯一 registry
- entry 自己暴露 shape 谓词
- variant/object 分组只在消费点局部派生

这能减少后续继续收口时的分叉面，也更符合“contract entry 才是一等节点”的方向。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

当你已经有“总注册表 + 分类标签”时，通常没必要再长期维护“每个分类的一张子表”。  
更稳的做法是：

1. 保留总注册表
2. 在条目上放分类信息
3. 让消费方按分类派生视图

这样新增或删除条目时，只需要改一个事实源，不容易漏同步。
