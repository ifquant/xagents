# 0406 Remove Schema Object Wrapper

本次提交移除了 `SchemaBundleContractEntry::schema_object()`，让 schema bundle entry 的主入口继续收口到 `schema(...)`。

## 为什么做这片

当前 `SchemaBundleContractEntry` 的最基础能力其实已经很清楚：

```rust
entry.schema(&bundle)
```

它返回这个 contract entry 对应的顶层 schema `Value`。

而 `schema_object()` 只是对这个返回值再包一层：

```rust
entry
    .schema(&bundle)
    .as_object()
    .expect(...)
```

也就是说，它没有额外契约语义，只是把一段非常短的读取路径单独命名成了公共 helper。

既然前面几轮都在删掉“只承担镜像/包装作用”的 API，这层也应该继续收掉。

## 改了什么

### 1. 删除 `schema_object()`

从 `crates/protocol/src/lib.rs` 的 `SchemaBundleContractEntry` 上移除了：

```rust
pub fn schema_object(...)
```

现在 entry 的公共基础读取入口继续只保留：

```rust
schema(...)
```

### 2. protocol 测试改为直接读取 schema object

协议层测试里原先有几处：

```rust
entry.schema_object(&bundle)
```

现在统一改成显式写出：

```rust
entry
    .schema(&bundle)
    .as_object()
    .expect("schema bundle entry should serialize as object")
```

这样读代码的人会更直接地看到：

- 先取 schema value
- 再断言它序列化成 object

### 3. cli 守卫同步收口

CLI 里的 schema pretty-json 守卫也同步切成同样的调用路径，不再走额外包装。

这意味着 `protocol` 和 `cli` 在“需要 object 时如何取”这件事上再次统一：

- 基础入口只有 `schema(...)`
- object 视图是消费点上的显式断言

## 结果

这片之后，`SchemaBundleContractEntry` 的公共接口更聚焦：

- `schema(...)` 是最基础的顶层入口
- 更具体的 object/variant 读取 helper 只保留那些真正有额外语义压缩的接口
- 不再保留纯粹把 `as_object().expect(...)` 包一下的公共方法

这能继续减少“看起来很多 API，实际只是一路层层转发”的情况。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

一个 helper 值不值得保留，关键不在于“能不能少写几行”，而在于它有没有压缩新的语义。

如果它只是：

1. 调一次基础方法
2. 接一段非常直接的标准库/serde 调用
3. 没有引入新的业务约束

那它通常更像“包装层”，而不是“真正的抽象层”。
