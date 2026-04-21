# 0271 把 shell 回放内容当作 printf 数据

## 背景

`repeat last output` 的 heuristic planner 会把上一轮 final output 包装成一条 shell 工具指令。旧实现已经做了单引号转义，可以避免输出内容打破 shell 引号结构，但它仍然生成这种命令：

```bash
printf '<上一轮输出>\n'
```

这里有一个更细的边界：`printf` 的第一个参数是 format string，不是普通数据。如果上一轮输出包含 `%s`、`%d`、`\c` 这类 printf 语义字符，即使没有命令注入，也可能改变实际回放内容。

## 本次修改

- 新增 `shell_printf_line_command(...)` helper。
- `repeat last output` 改为生成：

```bash
printf '%s\n' '<上一轮输出>'
```

- resumed placeholder fallback 也改为先拼出完整文本，再用同一个 helper 作为 `%s` 参数输出。
- 新增测试覆盖包含 `%s` 和 `\c` 的上一轮输出，确保它们作为数据原样进入 replay 结果。

## 为什么这样改

shell 命令拼接有两层问题：

- shell quoting：防止数据逃逸出引号，变成新命令。
- program-level interpretation：防止数据被被调用程序当成格式、选项或控制序列解释。

这次修的是第二层。`printf '%s\n' "$data"` 的语义是“把数据作为字符串参数输出”，而不是“把数据当格式模板执行”。在当前代码里我们仍使用单引号转义来表达参数，因为命令最终会交给 `sh -lc`。

## 验证

```bash
cargo test -p xagents-runtime resumed_last_output_replay_treats_output_as_printf_data
cargo test -p xagents-runtime resumed_plain_text_request_can_route_to_last_output_tool_plan
```
