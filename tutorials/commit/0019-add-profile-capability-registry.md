# 0019 add profile capability registry

## 这次改了什么

这次把 profile 装配从“只解析 `planner_router_binding`”推进到“统一校验 capability”：

- `crates/brains` 新增 `BrainRegistry`
- `crates/runtime` 新增 `CapabilityRegistry`
- `crates/cli` 启动 runtime 前先校验 profile

这样 `planner router` 和 `brain bindings` 都会走同一条装配入口，profile 写错时会更早失败。

## 为什么要这样做

前一阶段我们已经把 resumed coordinator 的路由能力抽成了 `planner_router_binding`，但 `brain_bindings` 还是纯字符串列表，没有真正进入装配链路。

如果继续放着不管，后面会出现两个问题：

1. profile 一部分字段会被 runtime 真正消费，另一部分只是“看起来像配置”
2. 错误 binding 可能直到后面接真实 provider 时才暴露，定位成本会越来越高

这一步先不接真实模型，而是先把“配置必须可解析”这件事钉死。

## 代码结构怎么理解

`BrainRegistry` 负责回答一件事：某个 brain binding 名称是否存在，以及它属于哪一类能力。

目前先固定三类：

- `Model`
- `Knowledge`
- `Action`

`CapabilityRegistry` 则是 runtime 侧的统一入口，它把两类能力注册表组合起来：

- `PlannerRouterRegistry`
- `BrainRegistry`

CLI 在读取 profile 后先做两步：

1. `validate_profile(profile)`
2. `resolve_planner_router(profile)`

也就是说，profile 从“文本配置”提升成了“启动前必须通过 capability 校验的配置”。

## 这对后续实现有什么意义

后面如果要继续向 Claude Code 风格靠拢，这层会成为真实 provider 装配的稳定入口。下一步可以沿着这个方向继续扩：

- 给 `model.stub` 这类 binding 接入真正 provider factory
- 把 profile 中不同 binding 的实例化策略分开
- 再决定哪些能力是全局单例，哪些能力按 session 或按 task 创建

这样做比直接把真实模型调用塞进 coordinator 更稳，因为边界先定住了。

## 这次怎么验证

执行：

```bash
cargo test
```

重点覆盖：

- builtin planner router 可解析
- builtin brain bindings 可解析
- `coding-default` / `domain-blank` profile 能通过 capability 校验
- 未注册的 planner router / brain binding 会直接失败

## 没做什么

这次没有做这些事：

- 没接真实 LLM provider
- 没接真实 knowledge provider
- 没把 runtime 改成真正按 binding 实例化 brains
- 没改 session / tool / protocol 结构

## 补充知识

一个很实用的 Rust 设计点：

先做“名字可解析的 registry”，再做“真实对象实例化”，通常比一开始就把所有 factory 和生命周期揉进去更稳。因为前者先锁定了配置边界，后者才是实现细节。

另一个协作经验：

像 `brain_bindings` 这种字段，如果已经进入 profile，就应该尽快让它进入真正的校验链路。否则它会变成误导协作者的“假配置项”。
