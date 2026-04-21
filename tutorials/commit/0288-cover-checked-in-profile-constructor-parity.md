# 0288 覆盖 checked-in profile 与构造器一致性

## 背景

`xagents` 同时有两套 profile 来源：

- Rust 构造器：`AgentProfile::coding_default()` / `AgentProfile::blank_domain(...)`
- 随仓 JSON：`profiles/coding-default.json` / `profiles/domain-blank.json`

前面已经修过默认 profile 的 shell 自动批准风险，因此 profile 默认值不能只靠人工约定。否则以后可能出现 Rust 构造器改了，但 checked-in JSON 没跟上，或者反过来。

## 本次修改

- 增加 `checked_in_coding_profile_matches_constructor`。
- 增加 `checked_in_domain_blank_profile_matches_constructor`。
- 保留原有 `coding-default` 不自动批准 shell 的专项测试。

## 设计原则

profile 是安全边界的一部分。默认 profile 的 Rust 构造器和 checked-in JSON 应该是同一个契约的两种表达，而不是两份可能漂移的配置。

这类测试不改变运行时行为，但能在默认权限、planner binding、budget、timeout 等字段漂移时立刻失败。

## 验证

```bash
cargo test -p xagents-core checked_in_coding_profile_matches_constructor
cargo test -p xagents-core checked_in_domain_blank_profile_matches_constructor
cargo test -p xagents-core --lib
```
