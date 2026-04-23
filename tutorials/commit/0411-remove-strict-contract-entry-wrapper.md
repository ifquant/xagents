# 0411 Remove Strict Contract Entry Wrapper

本次提交移除了测试里的 `contract_entry(...)`，让 `protocol` 和 `cli` 的 schema 守卫直接引用 `SCHEMA_BUNDLE_CONTRACT` 里的既有条目。

## 为什么做这片

上一轮已经把可选查找包装 `contract_entry_named(...)` 删掉了，只剩：

```rust
contract_entry("...")
```

这层 helper 虽然比 `Option` 版本更直接，但本质上仍然是在做一件很薄的事：

1. 扫描 `SCHEMA_BUNDLE_CONTRACT`
2. 按 key 找到固定 entry
3. `expect(...)`

而在当前测试里，这些 entry 的集合和顺序本身已经是稳定 contract 的一部分。既然如此，再保留一层字符串查找包装，其实只是在把“固定条目”重新绕回到名字查找。

因此这片继续收口到更直接的形式：

- 直接使用 `SCHEMA_BUNDLE_CONTRACT[n]`
- 不再保留最后一层命名查找 helper

## 改了什么

### 1. 删除 protocol 测试里的 `contract_entry(...)`

原来：

```rust
let execution_event = contract_entry("execution_event");
```

现在直接变成：

```rust
let execution_event = SCHEMA_BUNDLE_CONTRACT[0];
```

其他几个固定条目也一样：

- `[1]` -> `planner_context_packet`
- `[2]` -> `session_compaction`
- `[3]` -> `session_snapshot`
- `[4]` -> `tool_call`
- `[5]` -> `tool_result`

### 2. cli 测试同步改成直接引用总 contract 表

`crates/cli/src/main.rs` 里的 schema pretty-json 守卫之前也还在走这层 helper。现在也统一切成直接引用 `SCHEMA_BUNDLE_CONTRACT` 的对应条目。

这样 `protocol` / `cli` 两边的测试再一次统一到同一个事实源：

- 不再通过 helper 查“名字”
- 而是直接拿 contract 表里已经固定好的条目

### 3. 负向查找仍然保留显式总表断言

和上一轮一样，真正需要验证“某个 key 不存在”的地方，仍然直接对 `SCHEMA_BUNDLE_CONTRACT` 做显式查找。

也就是说：

- 固定已知条目：直接用总表条目
- 不存在条目：直接对总表写查找断言

中间不再有 helper 层。

## 结果

这片之后，schema contract 测试的 lookup 路径最短了：

- 所有已知 entry 都直接来自 `SCHEMA_BUNDLE_CONTRACT`
- 不再通过额外 helper 二次查找

这让测试依赖关系更清楚，也进一步减少了“测试 helper 冒充契约层”的风险。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

当一组对象本身已经以稳定顺序存在于单一事实表里时，测试代码里再额外加一层按名字查找 helper，未必会更清晰。

如果测试目标就是验证这张事实表本身，那直接引用事实表，往往比“绕一层 helper 再拿回来”更直接。  
关键是要保证这张表确实已经被当作稳定 contract 对待。
