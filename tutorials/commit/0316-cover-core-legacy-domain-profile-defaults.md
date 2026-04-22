# 背景

前面已经补了两层 profile 兼容测试：

- coding 风格旧 profile 的 `from_value`
- coding/domain 风格旧 profile 的 file load

但 domain 风格在协议层还缺一个和 coding 对称的“纯 serde 默认值”测试。

# 主要目标

补一条 `crates/core` 单测，直接锁定旧版 domain profile JSON 缺少新加字段时，会稳定回落默认值。

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0316-cover-core-legacy-domain-profile-defaults.md`

新增测试 `legacy_domain_profile_defaults_new_control_plane_and_brain_fields()`，它直接对一个旧版 domain profile JSON 做 `serde_json::from_value(...)`，并断言：

- `control_plane_policy == ControlPlanePolicy::default()`
- `planner_brain_binding == None`
- `critic_brain_binding == None`

# 关键知识

这里补的是 domain 线的“协议层约束”，和 file-load 测试形成互补：

- `from_value` 负责钉住 serde 契约
- `load_from_path` 负责钉住磁盘加载路径

两者都在，domain profile 这条线才算闭合。

# 补充知识

配置兼容测试做成“coding 一组、domain 一组”通常比只测一个通用样本更稳。因为这两类 profile 的默认业务意图不同，后续演进时也更可能被分别改坏。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_domain_profile_defaults_new_control_plane_and_brain_fields
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 CLI profile 选择逻辑，也没有补 runtime 对旧 domain profile 的端到端验证；只把 domain 风格 profile 的 core 级 serde 默认值契约补齐。
