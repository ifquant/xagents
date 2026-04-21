# 0285 在解析路径前校验 filesystem action

## 背景

`filesystem` tool 只支持两个动作：

- `read`
- `list`

前一轮已经在 schema 里把 `action` 声明成枚举。但 executor 的实际顺序仍是先解析 `path`，再进入 `match action`。这会带来一个不必要的副作用：即使 action 明显无效，executor 也会先尝试 canonicalize 路径。

## 本次修改

- 在 `run_filesystem` 读取到 `action` 后立即校验是否为 `read` / `list`。
- 无效 action 直接返回 `ToolErrorKind::Validation`。
- 无效 action 不再触发 path 解析、canonicalize 或越界路径检查。
- 增加 `filesystem_rejects_unsupported_action_before_path_resolution` 测试，使用 `action: "write"` 搭配 `path: "../outside.txt"`，确认 action 校验会先返回。

## 设计原则

校验顺序也是安全边界的一部分。对于静态可判定的字段，应该先做最便宜、最局部的校验，再进入文件系统访问。

这样有两个好处：

- 错误原因更稳定：无效 action 始终是 action validation error。
- 副作用更少：无效请求不会触发路径 canonicalize 或其他 I/O。

## 验证

```bash
cargo test -p xagents-tools filesystem_rejects_unsupported_action_before_path_resolution
cargo test -p xagents-tools
```
