# 0286 工具路径越界返回 typed validation

## 背景

`filesystem` 和 `search` 都会把用户传入的 `path` 限制在 tool 的工作目录内。之前的防线已经存在，但错误形态不够准确：

- `../secret.txt` 会被拒绝
- 绝对路径会被拒绝
- 指向工作目录外部的 symlink 会被拒绝

问题是这些拒绝通过 `anyhow` 冒泡，runtime 会把它们统一记成 `ToolErrorKind::ExecutionFailed`。这不符合语义：路径越界是输入校验失败，不是工具执行失败。

## 本次修改

- `resolve_workspace_path` 现在返回两层结果：
  - 外层 `anyhow::Result` 表示工作目录损坏、I/O 等执行环境错误
  - 内层 `Result<PathBuf, ToolResult>` 表示用户路径是否通过 workspace 边界校验
- `../`、绝对路径、平台 prefix 这类路径语法越界返回 `ToolErrorKind::Validation`。
- symlink canonicalize 后逃逸工作目录也返回 `ToolErrorKind::Validation`。
- 更新 `filesystem` 和 `search` 的路径越界测试，断言它们得到 typed validation，而不是非结构化 `Err`。

## 设计原则

错误类型应该告诉 planner 和 replay 层“下一步该修正什么”。

如果是用户请求本身非法，就应该是 `Validation`，让上层可以生成更具体的修正或解释。如果是运行环境坏了，例如工作目录不存在或不可 canonicalize，才继续走外层执行错误。

## 验证

```bash
cargo test -p xagents-tools filesystem_rejects_paths_outside_working_dir
cargo test -p xagents-tools search_rejects_absolute_paths_outside_working_dir
cargo test -p xagents-tools
```
