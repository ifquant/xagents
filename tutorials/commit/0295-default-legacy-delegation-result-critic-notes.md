# 0295 兼容旧 DelegationResult 缺失 critic_notes

## 背景

`DelegationResult` 描述子任务执行结果，会进入 runtime 事件和 planner observation。`critic_notes` 是后续补充的诊断字段，用来保存 critic 对 delegation 结果的补充意见。

旧事件或旧模型适配层产生的 delegation result 可能没有 `critic_notes`。如果这个 `Vec<String>` 没有默认值，反序列化会失败；这和它的语义不匹配，因为没有 critic notes 应该表示“没有附加诊断”，而不是“结果无效”。

## 本次修改

- 给 `DelegationResult.critic_notes` 增加 `#[serde(default)]`。
- 新增 `legacy_delegation_result_defaults_critic_notes` 测试。
- 测试构造旧格式 JSON，确认缺失 `critic_notes` 时默认解析为空数组。

## 设计原则

结构化结果里的必填业务字段仍然保持必填，例如 `status` 和 `summary`。但附加诊断字段应该向后兼容，避免旧事件日志或旧 provider 输出因为非关键字段缺失而无法 replay。

这个规则也适合后续协议演进：新增一等 typed signal 时，如果它不是旧数据成立所必需，就应该显式给出 legacy fallback。

## 验证

```bash
cargo test -p xagents-core legacy_delegation_result_defaults_critic_notes
cargo test -p xagents-core --lib
```
