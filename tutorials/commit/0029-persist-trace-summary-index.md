# 0029 persist trace summary index

## 背景

上一提交已经把 planning trace 的摘要字段定义出来了，但实现还是“每次 `resume` 或 CLI 列表时，重新扫描整条事件流现算”。

这种方式在功能上没问题，但它有两个现实缺点：

- session 越大，列表越慢
- `session` 层明明已经知道事件是怎样逐条写入的，却没有顺手把可索引的信息保留下来

所以这一步把 trace summary 从“临时计算结果”推进成“session 自己维护的二级索引文件”。

## 主要目标

这次只解决一件事：

- 在 `session` crate 内部，把每个 session 的 planning trace summary 同步写到独立文件里

不改 `runtime` 的 planner 协议，不改 `core` 的事件类型，也不改 CLI 的交互模型。

## 改动概览

这次主要改了：

- `crates/session/src/lib.rs`
- `README.md`

并新增教程：

- `tutorials/commit/0029-persist-trace-summary-index.md`

具体行为变成：

1. `append()` 先把事件追加到 `events/<session-id>.jsonl`
2. 如果该事件带 `PlanningTraceId`，就同步更新 `trace-summaries/<session-id>.json`
3. `resume()` 时优先读这个索引文件
4. 如果索引文件不存在，仍然回退到事件流扫描，兼容旧 session

## 关键知识

### 为什么索引文件放在 `session` crate 内部

因为“事件日志如何存、摘要如何派生、恢复时怎么回退”都属于持久化策略。

如果把这层逻辑泄漏到 `runtime`，后面想把 JSON 文件替换成别的存储时，边界就会被污染。现在把它封在 `session` crate 内，后续替换存储实现时风险更低。

### 为什么仍然保留回退重建

因为仓库里已经有旧 session 数据，它们只有 `events/*.jsonl`，没有新的 `trace-summaries/*.json`。

如果这一步直接强依赖索引文件，就会把旧数据变成不可用状态。更稳妥的做法是：

- 新 session 自动写索引
- 旧 session 缺索引时自动重建

这样迁移成本几乎为零。

## 补充知识

一个很实用的工程原则是：

二级索引不是新的真相来源，它只是主日志的派生缓存。

这能让你在设计索引时更保守。即使索引丢了、坏了，系统仍然可以退回主日志重建，而不是直接失去数据可用性。

另一个小知识点是：

给“增量更新”和“全量重建”同时留出口，通常比一开始就追求单一路径更稳。前者负责性能，后者负责恢复和兼容。

## 验证

执行：

```bash
cargo fmt
cargo test
```

重点验证：

- trace summary 索引会跟随 `append()` 落盘
- `resume()` 会优先读取已持久化的 summary
- 没有索引文件时，仍能从事件流回退恢复

## 未覆盖项

这次故意没有做：

- trace summary 的排序、过滤、分页
- 多 session 聚合查询
- 索引损坏后的自动修复策略
- 更细粒度的 trace outcome 分类
