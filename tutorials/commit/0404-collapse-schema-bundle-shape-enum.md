# 0404 Collapse Schema Bundle Shape Enum

本次提交把 `crates/protocol` 里的内部 `SchemaBundleShape` 枚举删掉了，改成直接在 `SchemaBundleContractEntry` 上保存一个 `is_variant: bool`。

## 为什么做这片

前几轮已经持续把 schema bundle contract 收口到：

- `SCHEMA_BUNDLE_CONTRACT`
- `SchemaBundleContractEntry`

并删掉了外围的各种镜像层。

这时再回头看 `SchemaBundleShape`，会发现它只剩两个值：

- `VariantOneOf`
- `Object`

而外部真正消费的只有：

- `entry.is_variant()`
- `entry.is_object()`

也就是说，这个 enum 在当前阶段已经没有更高的信息密度了，它只是用一个两值枚举去表达一个布尔事实。

既然目标是继续压缩中间层，那就应该把这层也收掉。

## 改了什么

### 1. 删除 `SchemaBundleShape`

从 `crates/protocol/src/lib.rs` 删除：

```rust
enum SchemaBundleShape {
    VariantOneOf,
    Object,
}
```

它不再作为内部 shape 中转层存在。

### 2. `SchemaBundleContractEntry` 改成直接保存布尔语义

原来 entry 结构里是：

```rust
shape: SchemaBundleShape
```

现在改成：

```rust
is_variant: bool
```

也就是直接把当前真实需要的那一个判断维度存下来。

### 3. 保持外部消费 API 不变

虽然内部存储方式变了，但 `SchemaBundleContractEntry` 的消费接口没有变化：

- `is_variant()`
- `is_object()`

仍然都保留。

区别只是：

- 以前它们去匹配 enum
- 现在它们直接读布尔值

所以这是一片纯内部 contract 收口，不影响外部测试语义，也不影响 CLI 的 schema 守卫路径。

### 4. `PartialEq` 同步切到真实契约字段

之前手写 `PartialEq/Eq` 是为了避免函数指针比较警告。现在这层也同步从：

- `key + shape`

改成：

- `key + is_variant`

也就是只比较真正代表 contract 语义的字段。

## 结果

这片之后，schema bundle contract 又少了一层中间表达：

- 不再需要一个内部 shape enum
- entry 自己直接持有“是不是 variant”这个事实
- `is_variant()` / `is_object()` 继续作为稳定消费接口存在

这让 contract 结构更直接，也更符合前面连续几片的方向：删掉只承担中转意义的内部建模层。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

并不是所有两值状态都值得保留成 enum。

如果一个内部枚举：

1. 只有两个值
2. 外部只做真假判断
3. 未来也没有明显扩展面

那它往往更适合被压成布尔语义。  
真正值得保留 enum 的场景，通常是“分支本身有独立语义、未来还会继续长”。
