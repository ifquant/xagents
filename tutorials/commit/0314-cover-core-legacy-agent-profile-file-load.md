# 背景

上一片已经验证过：旧版 `AgentProfile` JSON 在内存反序列化时，缺少新加的 `control_plane_policy`、`planner_brain_binding`、`critic_brain_binding` 会稳定回落默认值。

但真实用户场景不是直接调用 `serde_json::from_value`，而是从磁盘上的 profile 文件走 `AgentProfile::load_from_path(...)`。

# 主要目标

补一条 `crates/core` 单测，直接覆盖旧版 profile 文件的加载路径，确认磁盘上的老配置文件也能稳定兼容。

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0314-cover-core-legacy-agent-profile-file-load.md`

新增测试 `load_legacy_agent_profile_file_defaults_new_control_plane_and_brain_fields()`，它会：

1. 在临时目录写入一份旧版 `legacy-coding.json`
2. 通过 `AgentProfile::load_from_path(...)` 读取
3. 断言新加字段都按默认契约回落

# 关键知识

“能反序列化” 和 “真实加载路径安全” 不是完全同一件事。文件加载还多了一层：

- 文件读写
- 路径拼接
- 解析入口函数

如果只测纯 serde，不一定能覆盖真正被 CLI / runtime 调用的入口。

# 补充知识

对配置文件兼容性，最值得测的不是新文件，而是“用户磁盘上真实可能留下来的旧文件”。因为仓库里的 checked-in profile 往往会同步升级，真正容易漏掉的是历史文件加载路径。用临时目录直接写旧 JSON，是最低成本但最接近真实场景的做法。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core load_legacy_agent_profile_file_defaults_new_control_plane_and_brain_fields
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 CLI profile 选择逻辑，也没有补 session/runtime 对旧 profile 的端到端验证；只把 `AgentProfile::load_from_path(...)` 这条核心磁盘加载链路补齐。
