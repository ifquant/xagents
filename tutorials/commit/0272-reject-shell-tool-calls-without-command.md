# 0272 拒绝缺少 command 的 shell tool call

## 背景

`BasicToolExecutor` 是低层工具执行器。runtime 正常路径会先经过 profile 和 permission gate，再传入结构化 `ToolCall`。但执行器本身仍应对 malformed call 做基础校验，不能把缺失字段的执行型工具调用转换成真实命令。

旧实现里，`shell` 调用如果没有 `command` 字段，会默认执行一个 placeholder：

```bash
printf 'placeholder\n'
```

这不会直接扩大权限，但它会模糊边界：调用方传入的是无效 Execute tool call，低层却执行了 shell。

## 本次修改

- 新增 `BasicToolExecutor::validation_error(...)` helper。
- `shell` 分支要求 `arguments.command` 必须是字符串。
- 缺失或非字符串时返回 `ToolResult { success: false, error.kind: Validation }`。
- 新增测试 `shell_rejects_missing_command_argument`。

## 设计原则

授权边界和 schema 边界是两件事：

- runtime/permission gate 负责“这个工具是否允许执行”。
- executor 负责“这个工具调用是否满足最低输入契约”。

低层 executor 不应该替调用方补一个可执行命令，因为这会让上层更难区分“模型真的请求了 shell”还是“工具调用 malformed 但被悄悄兜底执行”。

## 验证

```bash
cargo test -p xagents-tools shell_rejects_missing_command_argument
cargo test -p xagents-tools shell_runs_from_canonical_working_directory
```
