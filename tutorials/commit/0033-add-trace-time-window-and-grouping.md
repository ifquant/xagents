# 0033 add trace time window and grouping

## 背景

上一提交已经让跨 session trace 查询具备了：

- 更稳定的全局 recent 语义
- 最小聚合统计

但还缺两个审计场景里很常用的能力：

- 我只看某个时间窗口内发生的 trace
- 我不只想看 path/outcome 总数，还想看更明确的 group-by 结果

所以这一步继续补 query API，而不是去碰 runtime 执行链。

## 主要目标

这次只做两件事：

- 给 `PlanningTraceQuery` 增加时间窗口过滤
- 给跨 session 聚合统计增加可配置的 `group_by`

## 改动概览

主要改动在：

- `crates/session/src/lib.rs`
- `crates/cli/src/main.rs`
- `README.md`

新增教程：

- `tutorials/commit/0033-add-trace-time-window-and-grouping.md`

现在 query 支持：

- `updated_after_ns`
- `updated_before_ns`
- `group_by: Vec<PlanningTraceGroupBy>`

CLI 对应变成：

```bash
xagents trace-search --updated-after-ns <ns> --updated-before-ns <ns>
xagents trace-search --group-by path
xagents trace-search --group-by outcome
xagents trace-search --group-by path-outcome
```

## 关键知识

### 为什么时间窗口要落在 query API，而不是 CLI 自己过滤

因为“按什么条件查 trace”是库层能力，不是命令行细节。

如果时间窗口只存在于 CLI：

- GUI 还得重新实现一遍
- daemon / RPC 还得再复制一遍
- 测试也只能测外层命令，不好直接验证过滤语义

把它放进 `PlanningTraceQuery` 之后，所有调用面都共享同一套规则。

### 为什么 group-by 要显式建模

如果聚合统计永远写死成两个 map：

- `path_counts`
- `outcome_counts`

后面一旦要做组合维度，例如 `path + outcome`，就会开始在返回结构外层继续补特殊字段，类型会越长越散。

这一步先引入 `group_by`，让查询方明确表达：

- 要按什么维度分组
- 需要哪些统计键

这样后面继续扩更复杂的统计时，边界更稳。

## 补充知识

时间窗口过滤和排序通常是一组配套能力。

如果系统只能排序却不能裁剪时间范围，长时间运行后你还是很难从海量结果里找到想看的那一段。

另一个实用点是：

group-by 的返回 key 最好一开始就做成稳定字符串，而不是临时拼接用户展示文本。这样 CLI、测试、未来 API 客户端都更容易消费。

## 验证

执行：

```bash
cargo fmt
cargo test
```

重点验证：

- 时间窗口能过滤掉窗口外的 trace
- `group_by` 会生成稳定的 grouped counts
- 既有 recent / aggregate / cross-session 行为不回归

## 未覆盖项

这次没有做：

- 自然语言时间范围解析
- 时间分桶统计
- top-N 聚合
- 更复杂的布尔查询表达式
