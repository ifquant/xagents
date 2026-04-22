# 0344 Cover CLI Help Schema Command Description

这次继续做大粒度对齐，不过目标不再是 README，而是把用户实际会看到的 `--help` 输出也纳入同一条契约。

上一片已经把两层文档对齐了：

- README 里的 `schema` 命令说明
- `CliCommand::Schema` 上的命令注释

但如果不锁住帮助输出，后面有人改了注释或 clap 文案，`cargo run -p xagents-cli -- --help` 里展示给用户的文字仍然可能和 README 漂开。这样外层文档看起来是对的，实际 CLI 帮助却回退成旧描述。

这次新增的测试直接生成 CLI long help，然后断言：

1. 帮助输出里存在 `schema` 子命令
2. 帮助输出里继续包含当前约定的说明文案：

`Print the pretty JSON schema bundle with execution, planner, tool, and session schemas.`

这样现在这条说明链会同时覆盖：

- README
- CLI 子命令注释
- 实际 `--help` 输出

这片仍然只是测试补强，没有改 runtime、protocol、planner、session 或 README 内容。

验证命令：

```bash
cargo test -p xagents-cli cli_help_describes_schema_bundle_command
cargo fmt --check
cargo test
```
