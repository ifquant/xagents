# 0256 关闭 shell tool spec 的 auto_allowed

## 背景

前面已经修过默认 profile 的 shell 自动批准问题：

- `coding-default` 仍然把 `shell` 放在 `tool_allowlist`
- 但 `permission_policy.allowlist` 不再包含 `shell`
- runtime 测试如果确实需要 shell，会显式构造 opt-in profile

这解决了 runtime permission gate 的主路径。但 `BasicToolExecutor::specs()` 里，`shell` 这个 tool spec 仍然声明 `auto_allowed: true`。目前 runtime 不直接用这个字段做最终批准，但它是公开工具元数据，后续 UI、schema consumer 或模型工具目录如果误用它，就会和 profile 权限边界表达冲突。

## 本次修改

- 将 `shell` tool spec 的 `auto_allowed` 改为 `false`。
- 保留 `filesystem` 和 `search` 的 `auto_allowed: true`，因为它们是 read-only 工具，且已经有工作目录限制。
- 新增 `shell_tool_spec_is_not_auto_allowed`，直接锁住 shell spec 的权限元数据。
- README 同步说明：默认 profile 不批准 shell，shell tool spec 也不声明自动允许。

## 取舍

这次不改变 runtime 执行能力：显式 opt-in 的测试 profile 仍然可以执行 shell，`full_shell_flow_persists_session` 继续通过。

一个小知识点：权限边界不应该只靠一个 gate。公开元数据、默认 profile、runtime gate 三层表达最好一致，否则后续新消费者很容易选错“看起来也能用”的字段。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-tools shell_tool_spec_is_not_auto_allowed
cargo test -p xagents-tools
cargo test -p xagents-core shell
cargo test -p xagents-runtime full_shell_flow_persists_session
cargo clippy -p xagents-tools --all-targets --all-features -- -D warnings
```
