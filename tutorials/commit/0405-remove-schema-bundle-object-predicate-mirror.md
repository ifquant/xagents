# 0405 Remove Schema Bundle Object Predicate Mirror

本次提交移除了 `SchemaBundleContractEntry::is_object()`，让 schema bundle contract 只保留一个 shape 谓词：`is_variant()`。

## 为什么做这片

上一轮已经把内部 shape enum 压成了：

```rust
is_variant: bool
```

这时再看 entry 对外暴露的两个谓词：

- `is_variant()`
- `is_object()`

会发现第二个其实只是第一个的镜像：

```rust
!entry.is_variant()
```

既然目标是继续缩减 contract 的重复表达，那这层镜像 API 也没必要继续保留。

## 改了什么

### 1. 删除 `is_object()`

从 `crates/protocol/src/lib.rs` 的 `SchemaBundleContractEntry` 上移除了：

```rust
pub const fn is_object(self) -> bool
```

从现在开始，entry 的 shape 判断只保留一条主语义：

```rust
entry.is_variant()
```

object 侧统一通过取反表达。

### 2. 内部 object schema helper 同步改成单一谓词

`object_schema(...)` 原来是：

```rust
self.is_object().then_some(...)
```

现在改成：

```rust
(!self.is_variant()).then_some(...)
```

也就是把“是不是 object”明确地落回“不是 variant”这一个来源。

### 3. protocol / cli 测试同步收口

两边测试里原先按 object 分组的地方，也都改成：

```rust
.filter(|entry| !entry.is_variant())
```

以及相关断言：

```rust
assert_eq!(!contract_entry(\"tool_call\").is_variant(), true);
```

这样后续读 contract 测试时，不会再看到两个并行 shape 谓词一起维护。

## 结果

这片之后，schema bundle contract 的 shape 判断更单一：

- `is_variant()` 是唯一 shape 谓词
- object 只是它的补集

这比同时暴露 `is_variant()` 和 `is_object()` 更直接，也更符合当前已经收口到布尔语义的内部结构。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

当两个 API 之间存在严格的互补关系时，通常只保留一个更基础的谓词更稳。

原因是：

1. 真实语义源只有一个
2. 另一个只是补集推导
3. 少一个公开入口，就少一层长期维护成本

这类“小镜像 API”在早期写代码时很顺手，但在持续收口阶段通常值得删掉。
