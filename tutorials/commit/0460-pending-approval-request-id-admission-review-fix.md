## 背景

上一提交把 `PendingToolApprovalHandle` 的 admission 从 `call.id` 提升成了“`request_id` 优先，缺失时回退 `call.id`”。这让 handle-based control surface 真正开始消费独立请求身份。

代码审查随后指出一个 API 质量问题：语义虽然已经切到了 `request_id`，但 typed inspection 结果和 helper error 还在说 `StaleCallId`。如果只是 `request_id` 变了、`call.id` 没变，调用方会被误导。

## 主要目标

把 stale 诊断改成和真实 admission 规则一致：

- 如果当前 stale 的原因是 `request_id`，就显式告诉调用方这是 request identity 失配
- 如果当前没有 `request_id`，仍然保留 `call.id` 作为 legacy fallback 诊断

## 改动概览

- 把 `PendingToolApprovalResolutionInspection::StaleCallId` 改成更通用的 `StaleHandle`
- `StaleHandle` 同时带：
  - `current_request_id: Option<PendingToolApprovalId>`
  - `current_call_id: ToolCallId`
- handle-based approve / deny 在 stale 时，优先报当前 `request_id`，只有 legacy fallback 场景才报 `call.id`

## 关键知识

控制面语义一旦切换，诊断面也必须跟着切。否则就会出现“行为按 A 规则执行，错误信息却还在讲 B 规则”的问题。对于这类 first-class control surface，这不是文案瑕疵，而是真正的 API 误导。

## 补充知识

这类 review-fix 的一个常见模式是：真正需要变化的不是匹配逻辑，而是 typed result 的表达能力。这里 admission matcher 本身已经是对的，问题在于结果类型太窄，只能把所有 stale 都压扁成 `StaleCallId`。这时候最好的修法通常不是在错误字符串里硬拼更多字，而是扩 typed enum，让上层可以做更准确的分支处理。

另一个经验是：当系统同时维护“新语义 + legacy fallback”两条路径时，最稳妥的 typed 结构往往要同时携带两套上下文。这样既能服务新语义，也不会丢掉旧路径排查信息。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有改 raw `approve_pending_tool_call(...)` / `deny_pending_tool_call(...)`
- 这次没有把 CLI admission 切到 `request_id`
- 这次没有推进 protocol / bridge control-plane
