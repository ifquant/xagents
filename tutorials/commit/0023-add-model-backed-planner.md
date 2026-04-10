# 0023 add model backed planner

## 这次改了什么

这次把 planner 从纯同步 heuristic 升级成了异步的、profile-aware 的 `model-backed` 路由层。

关键变化有三件事：

- `PlannerRouter` trait 改成 async
- 新增内置 router binding：`model-backed`
- `coding-default` 现在默认使用 `model-backed`

这意味着 planner 不再只是硬编码规则改写，而是已经能读取 profile 信息，再通过绑定到 profile 的 `model provider` 做路由决策。

## 为什么要把 PlannerRouter 改成 async

因为只要 planner 真的要走 model provider，它就不再是一个纯本地、纯同步的小函数了。

如果还硬保持同步接口，后面通常只会出现两种坏结果：

1. 为了迁就同步接口，把 model planning 偷偷挪到别的层
2. 把 planner 做成“看起来可插拔，实际上永远不能调用模型”的假边界

所以这一步虽然改动面比加几条 heuristic 大，但它把真正重要的扩展点先钉稳了。

## model-backed planner 现在怎么工作

当前实现还是 placeholder 级别，但链路已经是对的：

1. runtime 收集 profile 信息
2. 把这些信息包装成 planner context
3. 调用绑定到 profile 的 `model provider`
4. provider 返回一条结构化 route 提示
5. router 把它解析成：
   - tool path
   - knowledge path
   - action path
   - 或保持 model path

目前传给 planner 的上下文至少包含：

- `tool_allowlist`
- `brain_bindings`
- `result_schema`
- resumed planner prompt

这就是“profile-aware”的最小实现。

## 为什么 coding-default 现在切到 model-backed

因为如果默认 profile 还停在 heuristic，新的 planner 只会变成一个仓库里存在、但平时不会被真实使用的功能。

把 `coding-default` 切过去的意义是：

- 每次默认测试都在覆盖这条链路
- 后续所有 planner 能力演进都能直接落到主 profile

当前因为 model provider 还是 placeholder，所以这个变化仍然可控，不会引入外部依赖。

## 这次怎么验证

执行：

```bash
cargo test
```

重点看这些覆盖：

- builtin router registry 能解析 `model-backed`
- `coding-default` 仍能完成既有 search / resume / model / knowledge / action 流程
- 初始和 resumed 两类输入都能通过 async planner router 走通

## 没做什么

这次没有做这些事情：

- 没接真实 LLM planner 输出协议
- 没把 planner 的输出单独落成专门事件
- 没让 knowledge/action 结果自动触发下一跳 planner 决策
- 没改变 session 存储格式

## 补充知识

一个很常见的架构陷阱是：

大家先把 router 做成同步接口，因为“现在先简单一点”，结果等真正需要模型参与路由时，只能绕过原有边界重新开口子。

更稳的方式通常是：一旦你判断这个扩展点未来大概率会接模型，就尽早把它设计成 async。哪怕当前实现还是 placeholder，也比以后大范围返工要便宜。
