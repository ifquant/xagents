# 背景

前一轮里，delegation 已经具备了 `result_contract` 和 `result_payload`，但 `result_payload.content` 仍然只是字符串。  
这对 `SummaryText` 还勉强够用，但对 `ActionResult` 就不够了，因为 action provider 本来就返回 JSON，结果在 delegation 回流时又被压平回文本，parent planner 和 trace replay 只能看到一段字符串。

# 主要目标

这次提交只解决一个问题：

- 让 action-style delegation 保留结构化 payload，而不是只留文本摘要

这样后面的 merge、resume 和记忆恢复，才有机会读取真实 action 结果，而不是重新从一段文本里猜。

# 改动概览

这次主要改了四个地方：

1. `crates/core/src/lib.rs`
   - 把 `DelegationResultPayload.content` 从 `String` 升级为 `serde_json::Value`
   - 更新 round-trip 测试，确保 typed observation 仍然能稳定序列化和反序列化

2. `crates/runtime/src/lib.rs`
   - 新增 `delegation_result_payload_content()`，按 `DelegationResultKind` 生成 payload
   - `ActionResult` 会优先尝试把 worker 的输出解析成 JSON
   - `SummaryText` / `KnowledgeResult` / `CriticReview` 仍然保持字符串语义，但现在会包成 `Value::String`
   - 给 runtime 增加了 action delegation 测试，验证 `DelegationCompleted.result_payload.content` 里真的有结构化对象

3. `crates/session/src/lib.rs`
   - trace summary 改为使用 `preview_json()` 显示 delegation payload
   - `PlannerObservation::DelegationCompleted` 的摘要里也会带上 payload 预览

4. `README.md`
   - 补充说明 action-style delegation 现在会保留原始结构化输出

# 关键知识

## 为什么只把 `content` 改成 `Value`，而不是再加一层新字段

因为当前 contract 已经有：

- `kind`
- `format`
- `content`

这里真正的问题不是“缺少字段”，而是 `content` 的表达能力太弱。  
直接把它升级成 `serde_json::Value`，可以做到：

- 文本结果继续存成 `Value::String`
- JSON 结果直接保留对象/数组结构
- 不需要再增加一套并行字段，避免 schema 继续膨胀

## 为什么 `ActionResult` 要优先保留 provider 原始 JSON

因为 action provider 的输出通常天然就是结构化的：

- 动作名
- payload
- status
- 结果对象

如果先 stringify，再在 parent merge 时重新 parse，一方面容易丢信息，另一方面也让 trace/replay 失去可读性。  
所以这次的原则是：**能保留结构就不要先压平成文本。**

# 补充知识

## 补充 1：`serde_json::Value` 很适合做协议里的“半开放字段”

当一个协议的大框架已经稳定，但某个字段既可能是字符串，也可能是对象时，`Value` 是很实用的折中方案。  
它比“全部改成字符串”更保真，也比“立刻拆出很多细分 struct”更便于小步迭代。

## 补充 2：trace summary 最好直接吃结构化值，而不是自己拼文本

这次 session trace 改成 `preview_json(&payload.content)`，原因很简单：

- 如果 payload 已经是 JSON，对它再手写字符串格式就是重复劳动
- 直接预览 JSON，后续协议扩展时更不容易漏字段

# 验证

这次实际跑了：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib delegation
cargo test -p xagents-session --lib
cargo test
```

# 未覆盖项

这次还没做这些：

- 没有把 `KnowledgeResult` 再细化成结构化 retrieval schema
- 没有让 planner 显式基于 action payload 字段做更强的 merge 推理
- 没有扩 CLI 展示层，只补了 session trace summary
