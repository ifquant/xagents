# 0157: 修掉 xagents-tools 里的 `PathBuf` 形参告警

这次提交只做一个很小的类型收敛：把 `crates/tools/src/lib.rs` 里只读使用的 `working_dir` 形参从 `&PathBuf` 改成 `&Path`。行为没有变，调用方也不用改。

## 为什么要做

`clippy -D warnings` 会把 `ptr_arg` 当成硬错误。这里的问题不是功能错了，而是函数签名把“只需要借用路径”写成了“借用具体容器 `PathBuf`”。

`&Path` 更符合真实意图：

- 只读访问，不需要拥有路径
- `current_dir`、`join` 这些调用都能直接吃 `&Path`
- 以后调用方传 `Path`、`PathBuf` 或路径切片时都更自然

## 改了什么

1. 把 `run_shell`、`run_filesystem`、`run_search` 的 `working_dir` 参数统一改成 `&Path`。
2. 保持 `ToolContext` 仍然持有 `PathBuf`，因为上下文本身还是要拥有工作目录。
3. 不改任何文件读写、搜索或 shell 执行行为，只收紧签名。

## 验证

1. `cargo fmt`
2. `cargo clippy -p xagents-tools --all-targets --all-features -- -D warnings`
3. `cargo test -p xagents-tools --lib`

## 不包含

1. 不改 `ToolContext` 的数据模型。
2. 不改工具输入 schema。
3. 不碰 `xagents-core` 里的类型定义。

## 一个小知识点

`PathBuf` 和 `Path` 的区别，最容易记错的一点是：

- `PathBuf` 是“拥有路径”的可变缓冲区
- `Path` 是“借用路径视图”的只读切片

如果函数只读路径，优先写 `&Path`。这能减少不必要的具体类型耦合，也能顺手消掉一类 `clippy` 告警。
