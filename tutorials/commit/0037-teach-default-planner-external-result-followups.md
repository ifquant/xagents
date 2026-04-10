# 0037 teach default planner external result followups

## 背景

上一提交已经让 coordinator 在成功的 tool / knowledge / action 结果之后重新规划下一步。

但那一步还有一个缺口：

- runtime 主链已经会发起 replan
- 可默认 planner 并不真正理解这类 follow-up 输入

结果就是，这条链虽然在测试替身上能跑，但默认 heuristic / model-backed planner 对这种输入并没有正式语义。

## 主要目标

这次只做一件事：

- 让默认 planner 能识别“外部结果后的继续规划请求”

## 改动概览

主要改动在：

- `crates/runtime/src/lib.rs`
- `crates/brains/src/lib.rs`
- `README.md`

新增教程：

- `tutorials/commit/0037-teach-default-planner-external-result-followups.md`

现在对于类似下面这种输入：

```text
continue after tool result
original request: ...
tool: ...
result: ...
```

默认 planner 不再把它误判成“已经显式带了前缀的请求”，而是会把它当成一个正规的 follow-up planning 输入。

## 关键知识

### 为什么这个问题会出现

因为之前 planner 的一个很粗糙判断是：

- 只要 request 里出现 `:`
- 就把它当成显式执行前缀

这在处理：

- `shell:...`
- `fs:read:...`
- `knowledge:...`

时没问题。

但 follow-up request 是多行文本，里面自然也会出现：

- `original request: ...`
- `tool: ...`
- `result: ...`

这类冒号。如果继续沿用老规则，就会把真正的 replanning 输入误伤掉。

### 为什么默认先回到 model follow-up

因为这一步的主要目标不是立刻做更激进的多跳自动化，而是先确保：

- coordinator 发起的 replan 请求
- 默认 planner 确实能接住

对外部结果来说，最稳的默认行为就是：

- 把它视为新的观察
- 交给 model follow-up 来综合判断

后面如果要再做更强的工具化 follow-up，可以继续在这个基础上细化。

## 补充知识

agent 系统里，一个很常见的失败模式是：

“内部协议已经变了，但默认策略还停在旧假设上。”

这会导致主链看起来已经接通，实际上只有 mock 或特殊 case 能跑。修这种问题时，重点不是再补更多 mock，而是让默认路径真正理解新的输入形状。

另一个经验是：

当 request 从单行命令变成结构化多行观察后，很多老的字符串启发式都要重新审视。尤其是像 `contains(':')` 这种过于宽泛的规则，最容易误伤新协议。

## 验证

执行：

```bash
cargo fmt
cargo test
```

重点验证：

- 默认 model-backed planner 能识别 tool success follow-up
- heuristic planner 不再把 follow-up 结构误判成显式前缀
- 既有 runtime replanning 测试不回归

## 未覆盖项

这次没有做：

- follow-up 输入的更强结构化 schema
- 基于结果内容的更细粒度自动工具选择
- model-success 的默认继续策略
- 更复杂的停止条件
