# 背景

上一片已经验证过：旧版 `coding` 风格 profile 文件通过 `AgentProfile::load_from_path(...)` 加载时，缺少新加的 control-plane / brain-binding 字段会稳定回落默认值。

但仓库里还有另一条配置线：`domain-blank` 风格。它的特点是：

- `planner_router_binding = disabled`
- 没有工具白名单
- `brain_bindings` 走占位能力

这条线也需要单独钉住 legacy 文件加载契约。

# 主要目标

补一条 `crates/core` 单测，直接覆盖旧版 domain profile 文件的加载路径，确认老的 domain JSON 也能兼容新增字段。

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0315-cover-core-legacy-domain-profile-file-load.md`

新增测试 `load_legacy_domain_profile_file_defaults_new_control_plane_and_brain_fields()`，它会：

1. 在临时目录写入一份旧版 `legacy-domain.json`
2. 通过 `AgentProfile::load_from_path(...)` 读取
3. 断言新加字段都按默认契约回落

# 关键知识

配置兼容性最好按“真实 profile 家族”分别测，而不是只测一个代表样本。因为：

- coding profile 默认是 model-backed
- domain profile 默认是 disabled router + placeholder brain

两者的业务意图不同，更容易在后续演进里被分别改坏。

# 补充知识

对配置文件兼容性，最值钱的测试通常是“不同形态的真实旧样本”。不是字段越多越好，而是覆盖不同的配置族谱。这样才能防住“coding 线没事，但 domain 线加载炸了”这种隐蔽回归。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core load_legacy_domain_profile_file_defaults_new_control_plane_and_brain_fields
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 CLI profile 选择逻辑，也没有补 runtime 对旧 domain profile 的端到端验证；只把 `AgentProfile::load_from_path(...)` 在 domain 风格旧文件上的兼容链路补齐。
