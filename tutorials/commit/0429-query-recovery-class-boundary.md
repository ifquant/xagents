# 0429 - Query Recovery Failure Class 边界

## 背景

`claude-code-best` 的 query recovery 不是一条统一的“失败后再试试”路径。prompt-too-long、max-output、timeout 各自有不同恢复策略和停止条件。

`xagents` 已经有 `ToolFailureObservation`、`TimeoutObservation`、`BudgetExhausted` 这些结构化信号，但之前仍有一个问题：很多恢复语义还要靠 `failure_kind`、`timeout_kind`、`TurnCompleted.outcome` 或 `final_output` 这类字符串推断。

这轮 Phase 6 的目标是先把 recovery class 打成 typed signal，避免 runtime / planner / replay 继续靠字符串猜。

## 改动

本轮新增 `RecoveryClass`：

- `PromptTooLong`
- `OutputLimit`
- `Timeout`
- `ToolExecution`
- `ModelFailure`
- `PlannerExhausted`
- `BudgetExhausted`

并把它接到三条主线信号里：

- `ToolFailureObservation.recovery_class`
- `TimeoutObservation.recovery_class`
- `ExecutionEvent::BudgetExhausted.recovery_class`

所有新增字段都保持 legacy 兼容：旧事件没有这个字段时会默认成 `None`。

## Runtime 映射

runtime 现在会在关键 failure path 上写入 typed recovery class：

- tool 执行失败 => `ToolExecution`
- tool / brain timeout => `Timeout`
- model provider / brain execution failure => `ModelFailure`
- recovery planning 需要继续但 planner round 已耗尽 => `PlannerExhausted`
- step/tool budget exhaustion => `BudgetExhausted`

这样 planner 和 session replay 不需要再从 `failure_kind == "tool"` 或 `timeout_kind == "brain"` 这类字符串里猜恢复语义。

## 为什么不扩 query / CLI

Phase 6 是行为层和 replay 语义收口，不是分析面扩张。

本轮没有新增 CLI 参数、group-by、aggregate 维度，也没有改 `crates/protocol` 的实现。`RecoveryClass` 是 core 公共契约的一部分，所以 schema 导出会自然反映这些新增字段；这里暂停的是 protocol-only helper / registry / CLI 表层扩张，不是否认 runtime 主线需要 typed contract。

如果后续确实需要按 recovery class 搜索或聚合，再作为被动配套层进入 session / CLI，而不是在这轮抢先扩 query 笛卡尔积。

## 测试

覆盖点：

- core round-trip 和 legacy default。
- brains 能继续消费带 recovery class 的 tool failure / timeout observation。
- runtime timeout recovery 会携带 `RecoveryClass::Timeout`。
- planner round 耗尽导致 recovery 无法继续时，会携带 `RecoveryClass::PlannerExhausted`。
- runtime budget exhaustion 会携带 `RecoveryClass::BudgetExhausted`。
- session trace description 会展示 typed recovery class。

验证命令：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-session --lib
cargo test -p xagents-runtime --lib
cargo fmt --check
```

## 后续边界

`PromptTooLong` 和 `OutputLimit` 这两个 recovery class 这轮只先定义，不抢先实现完整策略。

它们应分别跟后续的 reactive compaction / output continuation 行为绑定，不能只为了“字段完整”提前制造假行为。
