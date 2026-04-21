# 0186 对齐 CLI help 里的真实 binary 名

## 背景

前几轮已经把 README 的命令示例统一成 `xagents-cli`，因为当前 crate 的实际 package / binary 名就是 `xagents-cli`。但 CLI 自己的 clap 元数据仍然把程序名写成了 `xagents`，并且 `trace` 子命令的帮助尾注也展示 `xagents trace ...`。

这会造成一个细节不一致：读者按 README 安装或运行 `xagents-cli --help` 时，help 文案却提示另一个命令名。

## 本次修改

- 将 clap 顶层 command name 从 `xagents` 改为 `xagents-cli`
- 将 `trace` 子命令 after-help 示例同步为 `xagents-cli trace ...`
- 增加 CLI 单测，锁住顶层 help 的 `Usage: xagents-cli`

## 为什么不新增 `xagents` alias

这次问题发生在帮助文案，不是 Cargo target 缺失。新增 alias 会改变发布面和二进制入口，风险高于收益。

当前更稳的做法是让 CLI 输出和现有 package / binary 名一致。如果以后产品决定正式把命令名改成 `xagents`，应该单独做 manifest、README、安装说明和兼容策略，而不是在一次文案修补里混入。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
```

