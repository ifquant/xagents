# 背景

`AgentProfile` 后来新增了几项关键字段：

- `control_plane_policy`
- `planner_brain_binding`
- `critic_brain_binding`

仓库里现有 profile 文件都已经同步了，但如果用户本地还保留旧 profile JSON，缺这些字段时也必须能稳定加载。

# 主要目标

补一条 `crates/core` 单测，直接锁定旧版 `AgentProfile` 缺少这些新字段时的默认回落契约。

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0312-cover-core-legacy-agent-profile-defaults.md`

新增测试 `legacy_agent_profile_defaults_new_control_plane_and_brain_fields()`，它构造一个旧版 profile JSON：

- 不提供 `control_plane_policy`
- 不提供 `planner_brain_binding`
- 不提供 `critic_brain_binding`

然后断言：

- `control_plane_policy == ControlPlanePolicy::default()`
- `planner_brain_binding == None`
- `critic_brain_binding == None`

# 关键知识

profile 兼容性和 event/session 兼容性一样重要。因为 profile 文件往往是用户手工保留、复制、改写的，一旦 schema 进化但加载器没有默认回落，问题就会直接出现在启动阶段，而不是跑到更深层逻辑才暴露。

# 补充知识

这类测试的价值主要在防“静默升级破坏”。你在代码里加字段时，当前仓库里的 checked-in JSON 往往会同步更新，所以仓库自带文件都能过；真正容易漏掉的是用户磁盘上的老配置。用一个手写旧 JSON 样本，才能把这个面真正测到。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_agent_profile_defaults_new_control_plane_and_brain_fields
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 `session` replay，也没有补 CLI profile 加载路径的额外断言；只把 `AgentProfile` 的 core 级 legacy 默认值契约补齐。
