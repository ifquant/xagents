# 0287 声明 read-only tools 的 timeout 错误类型

## 背景

runtime 执行 tool 时，会用 `profile.timeout_secs` 包住整个 tool future。也就是说，不只是 `shell` 会超时：

- `filesystem` 的异步文件系统访问可能被 runtime timeout 截断
- `search` 的 `rg` / `grep` 子进程可能被 runtime timeout 截断
- timeout 会作为 `ToolErrorKind::Timeout` 进入控制面恢复路径

之前 `ToolSpec.error_kinds` 只有 `shell` 声明了 `Timeout`，`filesystem` 和 `search` 只声明了 `Validation` / `ExecutionFailed`。这会让 schema/profile/UI 层低估 read-only tool 的真实失败类型。

## 本次修改

- 给 `filesystem.error_kinds` 增加 `ToolErrorKind::Timeout`。
- 给 `search.error_kinds` 增加 `ToolErrorKind::Timeout`。
- 扩展 `tool_specs_express_executor_validation_contracts` 测试，确保 shell / filesystem / search 都声明 timeout。

## 设计原则

`ToolSpec.error_kinds` 应该描述调用方可能观察到的失败类型，而不只描述 executor 函数内部主动构造的错误。

因为 timeout 是 runtime 对 tool execution 统一施加的控制面行为，所以 spec 也需要把这个失败类型暴露出来。否则上游只看 spec 时，会误以为 read-only tool 不需要处理 timeout recovery。

## 验证

```bash
cargo test -p xagents-tools tool_specs_express_executor_validation_contracts
cargo test -p xagents-tools
```
