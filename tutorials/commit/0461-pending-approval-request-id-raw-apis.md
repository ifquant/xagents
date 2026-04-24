## 背景

前几次提交已经把 pending approval 的 inspection handle 收口成了 `request_id` 优先，但 raw runtime control surface 还停在旧的 `session_id + call.id`。

这会留下一个很别扭的断层：调用方明明已经能看见稳定的 `request_id`，真正 approve / deny 时却还得把它翻译回 `call.id`。如果后续要做更完整的 runtime control plane，这条 raw API 断层迟早要补上。

## 主要目标

这次只补一个很窄的 runtime slice：

- 新增 request-id-native 的 raw approve / deny API
- 明确区分五种状态：当前匹配、cancelled、not waiting、stale request id、legacy `request_id = None`
- 明确要求 legacy / event-only pending approval 继续走旧的 `call.id` 兼容路径
- 不改变旧 `approve_pending_tool_call(...)` / `deny_pending_tool_call(...)` 的签名或语义

## 改动概览

- 在 `crates/runtime/src/lib.rs` 里新增了一个内部 request-id resolver
- 新的 raw approve / deny API 先按 `session_id + request_id` resolve 当前 waiting boundary
- resolve 成功后，不重新实现执行逻辑，而是回调现有的 call-id API
- 这样既补上了新的 request-id control surface，也把旧 API 的行为完整保留下来

## 为什么要显式拒绝 `request_id = None`

这是这次最重要的边界之一。

如果当前 pending approval 来自 legacy snapshot，或者只是 event-only pending boundary，那么它没有稳定的 `request_id`。这类状态不能被伪装成“request id 不匹配”，因为真正的问题不是 stale，而是这条边界根本还没升级到 request-id-native 控制面。

所以新的 request-id API 要明确报错，告诉调用方：

- 这不是当前 request id 错了
- 而是这条 pending approval 根本没有 request id
- 如果你要兼容这种历史边界，就继续走旧的 `call.id` API

## 关键知识

当系统同时维护“新主键”和“旧兼容键”时，最危险的做法不是保留旧 API，而是让新 API 悄悄退化成旧 API。这样调用方会误以为自己已经进入了 request-id-native world，实际上却仍在靠 legacy key 驱动控制面。

更稳的方式是：

- 新 API 只接受真正的新主键
- 旧 API 继续完整保留
- 两条路径之间的兼容关系由 runtime 显式声明，而不是靠调用方猜

## 补充知识

这里还有一个很实用的工程手法：新增控制面时，能复用旧执行 body，就不要复制一份新的执行 body。  
这次 request-id API resolve 成功后，直接委托给现有 call-id API。这样可以把变化集中在“如何找到当前审批请求”，而不是把“如何执行审批后的 tool call”再 fork 一遍。

另一个经验是，legacy 测试最好同时验证“新 API 显式拒绝”和“旧 API 仍然成功”这两面。只测前者，会漏掉兼容路径被误伤；只测后者，又看不出新控制面的边界到底有没有立住。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI 的 request-id approve / deny 命令
- 这次没有改 bridge / remote reconnect protocol
- 这次没有移除旧的 `session_id + call.id` 兼容 API
