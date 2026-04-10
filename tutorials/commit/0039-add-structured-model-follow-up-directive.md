# 0039 add structured model follow-up directive

这次不是继续扩功能面，而是把上一步刚做出来的 `model follow-up` 收口成一个更稳定的协议边界。

上一提交里，runtime 已经支持：

- 外部结果成功后回到 coordinator
- model 在 follow-up 回合里给出下一步
- 没有下一步就停

但当时的协议还是偏脆的，主要依赖：

- `next: ...`
- `continue with: ...`

这种文本约定。

它能跑，但问题也很明显：

- 不够稳定，容易被普通自然语言误伤
- runtime 里会残留很多 prompt 字符串判断
- 以后接真实模型时，测试和实现都会被文本格式绑死

## 这次改了什么

### 1. 在 `core` 里定义 `ModelFollowUpDirective`

位置：

- `crates/core/src/lib.rs`

新增类型：

```rust
pub struct ModelFollowUpDirective {
    pub next_instruction: String,
    pub summary: Option<String>,
}
```

这一步的意义不是“多一个 struct”，而是明确：

- 这是跨 crate 的协议边界
- follow-up model 输出，不再只是 runtime 私有字符串技巧

只要后面别的 provider、planner、甚至 remote protocol 也认这个类型，系统边界就会更稳。

### 2. runtime 改成 JSON-first 解析

位置：

- `crates/runtime/src/lib.rs`

现在解析顺序是：

1. 先尝试把 model 输出直接反序列化成 `ModelFollowUpDirective`
2. 如果失败，才退回兼容老的文本格式：
   - `next: ...`
   - `continue with: ...`

也就是说，系统新的主协议已经是结构化 JSON，老文本只是过渡兼容层。

## 为什么这一步很重要

Claude Code 风格的关键不是“多轮”本身，而是多轮行为要有稳定 contract。

如果 follow-up 仍然完全靠 prompt 里的自由文本，后面一旦接入真模型，你会遇到这些问题：

- 同一类输出，不同提示词写法就可能解析失败
- 测试只能断言模糊文本，不容易锁行为
- runtime 被迫知道越来越多 prompt 细节

而一旦先收口成结构化 directive：

- runtime 只关心字段
- provider 只关心生成协议对象
- 测试可以直接验证 `next_instruction`

这才更像一个工业化 runtime，而不是一堆临时 prompt glue。

## 为什么还保留文本 fallback

因为现在还是 placeholder 阶段，直接完全切掉旧文本约定，代价不值得。

所以这里用的是比较稳的迁移方式：

- 新协议：JSON-first
- 老协议：text fallback

这样既能让新实现开始依赖稳定类型，又不会马上把已有测试替身或手工实验流打断。

## 两个容易忽略的工程点

### 1. “结构化协议” 不一定等于 “大而全 schema”

这里先只定义了：

- `next_instruction`
- `summary`

没有急着做复杂字段，比如：

- confidence
- stop reason
- requires approval
- observation digest

这是对的。  
协议先做小、先稳定，再逐步扩，比一开始设计一个很大的 schema 更靠谱。

### 2. 兼容层最好放在 runtime 边界，而不是到处散落

这次文本 fallback 被集中在 `parse_model_follow_up_directive(...)`。

好处是：

- 以后删掉旧文本兼容时，改一个地方就够
- 不会把 `next:` / `continue with:` 散落到多个执行分支里

这是一种很典型但很值钱的“边界收口”手法。

## 验证

补了两类测试：

- `core` 里验证 `ModelFollowUpDirective` 可以序列化/反序列化 round-trip
- `runtime` 里验证结构化 JSON directive 可以被解析

并保持原有 runtime 回合测试全部通过。

最后运行：

```bash
cargo fmt
cargo test
```

全部通过。
