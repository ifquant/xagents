# 0160 - 解包 boxed planner artifact 的 runtime 集成点

## 背景

上一轮 `brains` 为了通过 `clippy::large_enum_variant`，把 `ModelResponseKind::PlannerArtifact` 从直接携带 `PlanningArtifact` 调整成了 `Box<PlanningArtifact>`。这个改动能降低 enum 的整体尺寸，但它也改变了跨 crate 消费端拿到的值类型。

`xagents-brains` 自己的测试可以覆盖构造端，却不能覆盖 `runtime` 里解析 model completion 的消费端。因此全 workspace `cargo clippy --all-targets --all-features -- -D warnings` 暴露出一个集成错误：`runtime` 仍然试图把 `Box<PlanningArtifact>` 当作 `PlanningArtifact` 返回。

## 改动

这次先修跨 crate 消费点：

- `crates/runtime/src/lib.rs` 在匹配 `ModelResponseKind::PlannerArtifact(artifact)` 时使用 `Some(*artifact)`，把 boxed artifact 解包回原来的 owned `PlanningArtifact`

这样 runtime 对外行为保持不变：model provider 如果直接返回 typed planner artifact，runtime 仍然拿到 owned artifact 并继续执行后续 planning flow。

同时，workspace 级 `clippy -D warnings` 继续暴露了 `runtime` 自身的既有 lint。本提交也把这些问题压平：

- 对 `repeat last output` 和 stdout chunk 记录路径折叠嵌套 `if`
- 移除一个 `Result<...>` 返回函数上的重复 `#[must_use]`
- 把 `or_else` 改成不需要闭包的 `or`
- 把手写 `Option::map` 改成 `strip_prefix(...).map(...)`
- 去掉两个 needless borrow
- 对当前不适合在检修里大重构的内部 coordinator 边界，使用局部 `#[allow(clippy::too_many_arguments)]` / `#[allow(clippy::large_enum_variant)]`

这些局部 allow 只标在 runtime 内部结构和编排函数上，不改变 public protocol，也不改变 planner/runtime 行为。

## 入门补充：为什么单 crate 验证不够

当一个 public enum 的 variant payload 类型变化时，构造端和消费端可能位于不同 crate。单独跑 `cargo test -p xagents-brains` 只能证明 `brains` 自己能编译，不能证明 `runtime` 的 pattern match 仍然正确。

这也是为什么跨 crate 类型调整后要补跑 workspace 级命令：

```bash
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

## 验证

本提交应至少重新验证：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```
