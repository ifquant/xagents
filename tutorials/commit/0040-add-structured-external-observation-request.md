# 0040 add structured external observation request

这次继续沿着 Claude Code 主线收紧，但目标不是“再加一个功能”，而是把 coordinator 观察外部结果时吃进去的输入也做成正式协议。

前两步我们已经做了两件事：

- `model` follow-up 有了 `ModelFollowUpDirective`
- runtime 不再只靠 `next:` 这种临时文本约定

但另一半其实还没完全收口：

- tool / knowledge / action 成功后
- coordinator 回给 planner 的 observation
- 仍然主要靠 `continue after ... result` 这种多行文本拼接

这意味着系统还是有一半协议是 typed，一半协议是 prompt text。

## 这次改了什么

### 1. 在 `core` 里定义 `ExternalObservationRequest`

位置：

- `crates/core/src/lib.rs`

新增结构：

```rust
pub struct ExternalObservationRequest {
    pub kind: String,
    pub originating_request: String,
    pub tool_name: Option<String>,
    pub result_summary: String,
}
```

这一步的意义是把“外部结果观察输入”明确成协议对象，而不是继续把它埋在 runtime 的字符串模板里。

### 2. runtime 改成 JSON-first 生成 observation

位置：

- `crates/runtime/src/lib.rs`

以前：

- `replan_request_from_tool_result(...)`
- `replan_request_from_brain_result(...)`

都会返回类似：

```text
continue after tool result
original request: ...
tool: ...
result: ...
```

现在优先返回 `ExternalObservationRequest` 的 JSON 序列化结果。只有序列化异常时，才退回老文本格式。

这一步让 coordinator -> planner 的观察输入也开始走结构化协议。

### 3. planner/router 改成优先识别结构化 observation

改动点：

- `HeuristicPlannerRouter`
- `ModelBackedPlannerRouter`
- `NullBrainProvider::planner_route(...)`

现在它们判断“这是不是外部结果 follow-up”时，不再只看：

- `continue after ...`

而是同时支持：

- `ExternalObservationRequest` JSON
- 旧的多行文本 observation

这样新的主协议可用，旧协议也不会马上断。

## 为什么这一步值钱

因为多步 agent runtime 最容易烂掉的地方，不是“不会继续”，而是中间层一直在传没有边界的 prompt 字符串。

如果你已经把输出 directive typed 化了，但输入 observation 还没 typed 化，系统还是会卡在半结构化状态：

- coordinator 生成的是字符串
- planner 解析的是字符串
- 测试断言的还是字符串片段

一旦进入真实模型、更多 provider、远程桥接，这种状态会越来越脆。

而这一步做完之后，至少主链已经开始对称了：

- 外部结果观察：`ExternalObservationRequest`
- model 下一步指令：`ModelFollowUpDirective`

这就是更像 runtime 协议，而不是 prompt glue 的方向。

## 为什么还保留旧文本 fallback

原因和上一步一样：现在还在骨架期，直接完全切断旧文本 observation 没必要。

更稳妥的迁移方式是：

- 新增 typed 主协议
- 在 runtime 边界集中保留 fallback
- 测试优先围绕 typed 协议写

这样后面真要删掉旧文本兼容层，也只需要动少数几个入口函数。

## 一个很重要的对称性

到这一步，runtime 的两个关键中间协议已经成对出现了：

1. `ExternalObservationRequest`
   coordinator 把外部结果交给 planner / model follow-up 时使用

2. `ModelFollowUpDirective`
   model 决定下一步 worker 指令时使用

这对后面继续往前推很关键，因为下一步你就可以自然考虑：

- 是否把 planner decision payload 再 typed 化
- 是否把 tool failure / review request 也变成正式 observation schema

而不是继续在字符串上堆特例。

## 两个容易忽略的工程点

### 1. 结构化协议最好放在 `core`

如果把这些类型只放在 runtime：

- brains 解析不到
- protocol 也很难复用
- 测试只能在 runtime 里做

放进 `core` 以后，它才是跨 crate 共享边界。

### 2. 兼容层最好集中在少数 helper

这次兼容老文本的逻辑集中在：

- runtime 的 observation parser / builder
- brains 的 planner follow-up parser

这样兼容层没有渗到执行主循环各处，未来清理成本才低。

## 验证

补了这些测试：

- `ExternalObservationRequest` round-trip
- brains placeholder planner 能识别结构化 observation
- runtime 原有 knowledge/tool/action follow-up 闭环全部继续通过

最后运行：

```bash
cargo fmt
cargo test
```

全部通过。
