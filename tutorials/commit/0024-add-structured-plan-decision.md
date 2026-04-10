# 0024 add structured plan decision

## 这次改了什么

这次把 planner 的输出协议从字符串 route 收口成了结构化 `PlanDecision`。

之前 `model-backed` planner 虽然已经是异步的，但它最终还在返回类似：

```text
route:search:needle:.
```

这种字符串协议短期能跑，长期很脆，因为一旦 planner 想表达更多信息，就只能继续堆字符串解析。

现在 planner 会返回一个结构化决策对象，至少包含：

- `path`
- `instruction`
- `reason`
- `confidence`
- `payload`

## 为什么这一步重要

字符串 route 的问题不只是“不优雅”，而是它会把后面的系统能力直接卡死：

- 想记录 planner 为什么这么选，很难
- 想增加置信度，很难
- 想把 payload 单独落盘或做审计，很难
- 想兼容不同 planner/provider 输出格式，也很难

所以这一步是在给后续真实 planner 接入提前清障。

## 这次改动的边界

### `core`

新增了稳定类型：

- `PlannedExecutionPath`
- `PlanDecision`

这两个类型现在属于跨 crate 的正式边界，而不是 runtime 内部私有协议。

### `brains`

placeholder model provider 在 planner mode 下，不再吐 `route:...` 字符串，而是直接序列化 `PlanDecision`。

### `runtime`

`PlannerRouter` trait 现在返回：

```rust
Option<PlanDecision>
```

runtime 再把它翻译成 worker prompt，并把 `reason/confidence` 带进 planning 决策文本。

这意味着：

- planner 决策和 worker 指令不再是同一个概念
- runtime 有了单独处理 planner 元信息的位置

## 为什么 heuristic planner 也要跟着改

因为如果只让 model-backed planner 返回结构化对象，而 heuristic planner 继续返回字符串，那系统里就会同时存在两套 planner 协议。

那样不会更灵活，只会更乱。

所以这一步把 heuristic planner 也统一到了 `PlanDecision` 上，确保 planner 层只有一套返回边界。

## 这次怎么验证

执行：

```bash
cargo test
```

重点看这些覆盖：

- 既有 search/fs/model/knowledge/action 路径仍然能跑通
- 自定义 planner router 测试仍然成立
- `coding-default` 的默认 `model-backed` planner 继续可用

## 没做什么

这次没有做这些事情：

- 没新增 planner 专属事件 schema
- 没把 `PlanDecision` 原样单独落盘
- 没做更复杂的多步 planning graph
- 没接真实外部 planner 模型

## 补充知识

一个很重要的系统设计原则是：

不要让“本来是结构化决策的数据”长期伪装成字符串协议。

前期为了快这样做很常见，但一旦这个边界已经开始跨模块、跨 provider、跨测试使用，就应该尽早收口成正式类型。否则以后每多加一个字段，都会变成一轮新的字符串兼容债。
