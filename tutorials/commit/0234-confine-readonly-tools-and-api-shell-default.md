# 0234 限制只读工具路径并收紧 API 默认 shell 权限

## 背景

上一轮已经把随仓 `coding-default` profile 的 shell 自动批准关掉了。继续审查时，又发现两个同类问题：

- `AgentProfile::coding_default()` 这个 public constructor 仍然会自动批准 `shell`
- `filesystem` 和 `search` 虽然是 read-only 工具，但路径参数可以使用绝对路径、`..` 或目录内 symlink 跳出工作目录

这两个问题都属于“默认能力边界太宽”。第一个影响库调用方，第二个影响默认自动批准的只读工具。

## 本次修改

`AgentProfile::coding_default()` 现在和 checked-in profile 对齐：

- `tool_allowlist` 里仍然包含 `shell`
- `permission_policy.allowlist` 不再包含 `shell`
- 需要 shell 自动执行的场景必须显式 opt-in

runtime 单测原本大量把 `AgentProfile::coding_default()` 当成 shell-enabled 测试夹具。本次新增 `shell_auto_approved_profile()`，让这些测试显式表达自己需要 shell 权限，而不是依赖生产默认值。

`BasicToolExecutor` 新增 `resolve_workspace_path(...)`：

- 拒绝绝对路径
- 拒绝 `..`
- 对工作目录和目标路径做 canonicalize
- 拒绝 canonical target 不在 canonical working dir 下的路径

这样 `filesystem` 的 `read` / `list` 和 `search` 的路径参数都会被限制在当前工作目录内，目录内 symlink 指向外部文件也会被拒绝。

## 测试覆盖

新增或保留的关键覆盖：

- `coding_default_constructor_does_not_auto_approve_shell`
- `checked_in_coding_profile_does_not_auto_approve_shell`
- `filesystem_rejects_paths_outside_working_dir`
- `filesystem_rejects_symlink_escape_from_working_dir`
- `search_rejects_absolute_paths_outside_working_dir`
- `full_shell_flow_persists_session`
- `search_turn_can_schedule_follow_up_read`

这些测试分别锁住 API 默认权限、checked-in profile 默认权限、只读工具路径边界，以及 runtime 里显式 opt-in 后的 shell/search 既有行为。

## 取舍

`shell` 仍然是已注册工具，不是从系统能力里删除。区别是默认 profile 和默认 constructor 都不再自动批准它。

这保留了后续 domain profile 或 test profile 显式开启 shell 的能力，同时避免“model-backed planner + default auto approval”组合直接跨过执行权限边界。

## 验证

```bash
cargo fmt
cargo test -p xagents-tools --lib
cargo test -p xagents-core --lib coding_default_constructor_does_not_auto_approve_shell
cargo test -p xagents-core --lib checked_in_coding_profile_does_not_auto_approve_shell
cargo test -p xagents-runtime --lib full_shell_flow_persists_session
cargo test -p xagents-runtime --lib search_turn_can_schedule_follow_up_read
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
```
