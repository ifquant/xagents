# 0028 add trace summary index

## 这次改了什么

这次给 planning trace 补了一个最小 summary/index 层。

之前 CLI 已经能：

- 列出 trace id
- 查看单条 trace 的完整事件链

但“只列 trace id”信息还是太少，每次都得再展开详情才能知道这条 trace 大概是什么。

现在 `session` 层会先从事件流里提炼出 `PlanningTraceSummary`，CLI 列表默认展示这些 summary 字段。

## summary 里现在有什么

当前最小 summary 包含：

- `trace_id`
- `request`
- `path`
- `instruction`
- `outcome`
- `event_count`

这意味着你先看列表时，已经能大致判断：

- 这条 trace 是什么请求触发的
- planner 选了哪条路径
- 最终大概是成功合并消息、工具完成，还是失败/拒绝

## 为什么先做 summary，不急着做真实索引文件

因为当前更重要的是确定“什么信息对 trace 浏览最有用”，而不是过早设计新的存储格式。

这一步继续沿用最保守的方式：

- 仍然从 session 事件流扫描
- 但先提炼成一个稳定 summary 结构

这样如果后面要做真正的二级索引，字段集合也更清楚，不容易返工。

## session 层现在多了什么

`SessionRecord` 现在多了：

- `planning_trace_summaries()`

另外新增了：

- `PlanningTraceSummary`

这让“trace 的完整 replay”和“trace 的快速浏览”分成了两层，而不是都用同一种重型输出。

## CLI 现在有什么变化

执行：

```bash
xagents trace <session-id>
```

不再只打印：

- `trace_id`
- `trace_events`

而是会连同 summary 一起打印，方便快速筛选哪条 trace 值得继续展开。

## 这次怎么验证

执行：

```bash
cargo test
```

重点覆盖：

- `SessionRecord` 能产出正确的 `PlanningTraceSummary`
- summary 中的 `request/path/instruction/outcome` 能从 trace 事件链里提炼出来
- CLI 编译和既有 trace/session/runtime 测试不回归

## 没做什么

这次没有做这些事情：

- 没落单独的 trace summary 文件
- 没做 trace 排序/过滤/分页
- 没做跨 session 聚合查询
- 没做图形化 trace explorer

## 补充知识

一个很好用的调试原则是：

不要让“列表视图”和“详情视图”承受同样的信息密度。

列表应该先给你足够多的判断信息，详情才负责把完整上下文展开。否则工具虽然功能完整，但日常使用会非常低效。
