# 0278 拒绝空 shell command

## 背景

前两轮把 malformed readonly tool call 收紧到 executor validation 边界。继续检查 `shell:` 时，还剩一个类似问题：

```text
shell:
```

runtime parser 会把它解析成：

```json
{ "command": "" }
```

旧的 tools executor 只拒绝缺失 `command`，但空字符串 command 会交给 `sh -lc ""`，最终成为一次成功的 no-op shell 执行。

这会模糊行为语义：调用方发起的是 malformed Execute tool call，但 runtime 结果可能看起来像成功执行。

## 本次修改

- `shell.command` 改为必须是非空字符串。
- 复用 tools crate 的 `required_non_empty_string_argument(...)` helper。
- 新增 tools 测试：
  - `shell_rejects_empty_command_argument`
- 新增 runtime parser 测试：
  - `parse_shell_tool_call_preserves_empty_command`

## 设计原则

runtime parser 不负责修正 malformed 输入，只负责保留结构化语义。executor 负责统一 validation。

因此：

- `shell:printf hello` 是合法 Execute tool call。
- `shell:` 是 malformed Execute tool call，应返回 validation error。
- runtime parser 应保留空 command，而不是丢弃、改写或转成 model path。

## 验证

```bash
cargo test -p xagents-tools shell_rejects_empty_command_argument
cargo test -p xagents-runtime parse_shell_tool_call_preserves_empty_command
cargo test -p xagents-runtime full_shell_flow_persists_session
```
