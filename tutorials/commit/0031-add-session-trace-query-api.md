# 0031 add session trace query api

## 背景

前一提交已经让 `xagents trace <session-id>` 支持最小过滤和排序，但那时查询逻辑还主要长在 CLI 里。

这会带来两个问题：

- 如果后面加 daemon、GUI 或 remote bridge，就得再复制一遍过滤/排序/分页逻辑
- 跨 session 搜索没有稳定边界，只能继续在 CLI 里临时拼装

所以这一步把 trace 查询从“CLI 小工具逻辑”提升成 `session` crate 的正式 API。

## 主要目标

这次只做两件事：

- 定义稳定的 `PlanningTraceQuery` / `PlanningTraceQueryResult`
- 在 `FileSessionStore` 上补一个最小跨 session 搜索入口

## 改动概览

主要改动在：

- `crates/session/src/lib.rs`
- `crates/cli/src/main.rs`
- `README.md`

新增教程：

- `tutorials/commit/0031-add-session-trace-query-api.md`

现在：

- 单 session 查询走 `SessionRecord::query_planning_trace_summaries()`
- 跨 session 查询走 `FileSessionStore::search_planning_trace_summaries()`
- CLI 只是把命令行参数映射成 query，再打印结果

## 关键知识

### 为什么查询对象要单独成类型

如果过滤参数只是散落在函数签名或 CLI 选项里，后面一旦要加：

- 分页
- 默认排序
- 组合过滤
- 远程 API 序列化

边界就会变得很难维护。

把它收口成 `PlanningTraceQuery` 以后，调用方只需要关心：

- 查什么
- 怎么排
- 从哪里开始
- 要多少条

而不用再自己拼查询逻辑。

### 为什么跨 session 搜索先走 session store，而不是 runtime

因为这件事本质上是“查持久化数据”，不是“执行 agent”。

如果把它挂到 runtime，后面 session 存储一旦换形态，runtime 也会被连带污染。把搜索边界留在 `session` crate，更符合前面已经定下来的存储隔离原则。

## 补充知识

分页最好尽早进入 API，而不是等数据量大了再补。

原因不是“现在性能一定有问题”，而是只要 API 一开始没留分页边界，后面加上时就容易打破调用方假设。

另一个经验是：

把 CLI 变薄，通常比把 CLI 做得更聪明更值钱。真正稳定的能力边界应该尽量落在库层，而不是命令行胶水层。

## 验证

执行：

```bash
cargo fmt
cargo test
```

重点验证：

- 单 session query 能过滤、排序并分页
- `FileSessionStore` 能跨多个 session 汇总 trace summary
- 旧 session 缺索引时仍可从事件流回退恢复

## 未覆盖项

这次没有做：

- 跨 session 聚合统计
- 更严格的全局 recent 定义
- 组合查询表达式
- 远程 RPC/HTTP 查询接口
