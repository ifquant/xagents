# 0233 收紧 session id 存储边界和默认 shell 权限

## 背景

这次来自一次安全审查，暴露了两个不同层面的默认边界问题：

- `SessionId` 是公开字符串，CLI 的 `continue` / `resume` / `trace` 可以直接把用户输入传到 `FileSessionStore`
- 随仓发布的 `coding-default` profile 同时使用 `model-backed` planner，并且把 `shell` 放进自动批准权限集合

前者会让 `../` 这类路径片段逃出 `.xagents-state`；后者会在接入真实 model provider 后，把 model 产出的 shell 计划直接变成自动执行路径。

## 本次修改

`FileSessionStore` 新增了 `session_storage_key(...)`：

- 拒绝空 session id
- 拒绝 `.` 和 `..`
- 只允许 ASCII 字母、数字、`-`、`_`、`.` 作为文件名片段
- `events`、`snapshots`、`compactions`、`trace-summaries` 四类路径都先通过同一个校验入口

`profiles/coding-default.json` 保留 `shell` 在 `tool_allowlist` 中，让系统仍然知道这个工具存在；但从 `permission_policy.allowlist` 中移除 `shell`，避免 checked-in 默认 profile 自动批准执行类工具。

README 也同步把 quickstart 从 shell 示例改成只读 `search` 示例，并说明 shell 实验 profile 需要显式 opt-in。

## 测试覆盖

新增了两条直接覆盖审查发现的测试：

- `file_session_store_rejects_path_traversal_session_ids`
- `checked_in_coding_profile_does_not_auto_approve_shell`

第一条验证恶意 session id 会在 append / resume / snapshot / compaction 四条文件路径上被拒绝。

第二条直接读取随仓提交的 `profiles/coding-default.json`，确认它仍注册 `shell`，但不把 `shell` 放进自动批准权限集合。

## 取舍

`AgentProfile::coding_default()` 仍保持原有测试夹具语义，因为 runtime 单测里大量使用它验证 shell 工具链路、失败恢复、timeout 和 critic/replan 行为。

真正面向 CLI 默认运行的是 `profiles/coding-default.json`，所以本次把安全默认值落在 checked-in profile 上，并用测试锁住这个事实。后续如果要把 API 构造器也改成安全默认，需要另起一轮，把 runtime 测试中的 shell 场景全部显式切到 test-only opt-in profile。

## 验证

```bash
cargo fmt
cargo test -p xagents-session --lib file_session_store_rejects_path_traversal_session_ids
cargo test -p xagents-core --lib checked_in_coding_profile_does_not_auto_approve_shell
cargo test -p xagents-runtime --lib full_shell_flow_persists_session
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo doc --no-deps --all-features
cargo package --workspace --locked --allow-dirty
git diff --check
```
