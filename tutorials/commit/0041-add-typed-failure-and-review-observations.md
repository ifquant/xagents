# 0041 add typed failure and review observations

这次不是扩新能力，而是把上一轮刚开始稳定下来的 observation protocol 补完整。

到上一步为止，主链已经有两块比较稳的中间协议了：

- `ExternalObservationRequest`
- `ModelFollowUpDirective`

但还有一半其实还是松的：

- failure 分支
- review 分支

虽然 runtime 能跑，但这里仍然主要靠：

- `error_message: String`
- `reason: String`

这种裸文本在内部传递。

## 为什么这会是问题

如果 success path 已经 typed 化，failure/review 还停留在裸文本，系统就会出现一种很常见的“半结构化”状态：

- 成功回合的继续规划边界比较稳定
- 失败回合和审查回合还是只剩一段字符串

这样后面你要做：

- 失败后重规划
- 审查后继续执行
- 失败/审查输入的远程桥接

就还是会被 prompt text 绑住。

Claude Code 风格真正难的地方，恰恰不是 happy path，而是失败后系统还能不能继续有秩序地工作。

## 这次改了什么

### 1. 在 `core` 里补两个 observation type

位置：

- `crates/core/src/lib.rs`

新增：

```rust
pub struct ToolFailureObservation {
    pub originating_request: String,
    pub failure_kind: String,
    pub error_message: String,
}

pub struct ReviewObservation {
    pub originating_request: String,
    pub review_reason: String,
}
```

这样 failure/review 也有了跨 crate 的正式边界，而不是只存在 runtime 内部。

### 2. runtime 的 `CoordinatorObservation` 改用 typed struct

位置：

- `crates/runtime/src/lib.rs`

以前：

- `ReviewRequest { originating_prompt, reason }`
- `ToolFailure { originating_prompt, error_message }`

现在改成：

- `ReviewRequest { observation: ReviewObservation }`
- `ToolFailure { observation: ToolFailureObservation }`

这意味着 runtime 内部自己也不再把 failure/review 当成随手拼的字符串，而是先构造成协议对象再传。

### 3. built-in planners 也学会识别这些 observation

位置：

- `crates/brains/src/lib.rs`
- `crates/runtime/src/lib.rs`

现在不只是 success 的 `ExternalObservationRequest` 会被视为 follow-up 输入。

如果传入的是：

- `ToolFailureObservation`
- `ReviewObservation`

built-in heuristic / model-backed 路由和 placeholder planner 也都能识别它们属于同一类“需要 follow-up 判断”的 observation。

## 这一步真正值钱的地方

不是“多了两个 struct”，而是 observation protocol 开始完整对称了：

1. success observation
   `ExternalObservationRequest`

2. failure observation
   `ToolFailureObservation`

3. review observation
   `ReviewObservation`

4. model next-step output
   `ModelFollowUpDirective`

当这些边界都变成正式类型以后，runtime 才更像一个协议驱动的执行系统，而不是不断在 prompt 字符串上堆特例。

## 为什么这次还没有直接做“失败后自动重规划”

因为这一层最好分两步做：

1. 先把协议边界收稳
2. 再改变行为策略

如果在边界还没稳定时就直接改失败恢复策略，很容易把“协议问题”和“策略问题”缠在一起，调起来会更乱。

现在先把 typed observation 补齐，下一步要做 failure-aware replanning 就会干净很多。

## 两个容易忽略的工程点

### 1. 不要让失败分支长期停留在字符串世界

很多系统一开始 happy path 结构化做得不错，但失败分支一直用 `String` 顶着。  
短期快，长期会让系统质量断层。

这次就是在补这条断层。

### 2. 先统一 observation，再统一 decision

当前我们已经先后做了：

- observation typed 化
- model directive typed 化

这说明下一步如果真要继续推进，最自然的方向会是：

- planner decision payload 的进一步 typed 化
- 或 failure/review 的实际 replanning policy

而不是再回头加更多 prompt 字符串规则。

## 验证

补了这些测试：

- `ToolFailureObservation` round-trip
- `ReviewObservation` round-trip
- placeholder planner 能识别结构化 failure observation
- placeholder planner 能识别结构化 review observation
- model-backed router 能识别这两类 observation

最后运行：

```bash
cargo fmt
cargo test
```

全部通过。
