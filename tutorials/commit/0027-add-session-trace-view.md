# 0027 add session trace view

## 这次改了什么

这次把 `PlanningTraceId` 从“事件里存在的字段”推进成了真正可查询的 session 视图。

新增了两层能力：

- `session` crate 可以按 `PlanningTraceId` 重新组装整条事件链
- CLI 新增 `trace` 子命令来查看 trace 列表或单条 trace 详情

## 为什么这一步重要

上一阶段我们已经把 trace id 挂到了事件上，但如果没有查询入口，它仍然只是“理论上能追踪”。

真正可用的最低标准是：

1. session 层能把相关事件重新聚合出来
2. CLI 能直接把这条链展示出来

否则每次都得手动扫描完整 JSONL，trace id 再好也很难用。

## session 层现在提供了什么

`SessionRecord` 新增了两个最小 API：

- `planning_traces()`
- `planning_trace(&PlanningTraceId)`

它们会把同一条 trace id 相关的事件聚合成 `PlanningTraceRecord`。

当前实现先用最稳的方式：直接扫描当前 session 的事件流，再按 trace id 分组，不急着做额外索引。

## CLI 现在怎么用

列出某个 session 的 trace：

```bash
xagents trace <session-id>
```

查看某条 trace 的完整事件链：

```bash
xagents trace <session-id> <trace-id>
```

当前输出是直接面向调试的纯文本/JSON 行，不做花哨渲染，优先保证可用性和可复制性。

## 为什么先不做索引

因为现在更重要的是先确认：

- trace 边界够不够稳定
- replay 出来的链条够不够有用

如果这两件事还没被验证，先上复杂索引只会增加维护负担。

所以这一步故意保守：

- 先能查
- 再考虑快查

## 这次怎么验证

执行：

```bash
cargo test
```

重点覆盖：

- `SessionRecord` 能按 `PlanningTraceId` 聚合事件
- CLI 编译和既有 session/runtime 测试不回归

## 没做什么

这次没有做这些事情：

- 没做 trace 二级索引
- 没做 TUI 或图形化 trace viewer
- 没做跨 session trace 聚合
- 没接外部 observability/query backend

## 补充知识

很多系统在“把 trace id 打进事件里”之后就停了，但这离真正可用还差一步。

只有当 trace 能被稳定拉出来、单独查看、直接对比时，它才真正从“埋点”变成“工具”。
