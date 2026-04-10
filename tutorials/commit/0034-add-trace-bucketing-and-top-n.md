# 0034 add trace bucketing and top-n

## 背景

前一阶段已经把 trace 查询推进到了：

- 时间窗口过滤
- group-by 聚合
- 跨 session 审计查询

但如果要做更长期的分析，只靠“列明细 + 总计数”还不够。常见问题会变成：

- 某段时间里哪类 trace 在上升
- 结果太多时，最主要的几个 group 是什么

所以这一步继续补查询统计层，而不是去改 runtime。

## 主要目标

这次只做两件事：

- 给 trace 聚合统计增加时间分桶
- 给统计结果增加 top-N 裁剪

## 改动概览

主要改动在：

- `crates/session/src/lib.rs`
- `crates/cli/src/main.rs`
- `README.md`

新增教程：

- `tutorials/commit/0034-add-trace-bucketing-and-top-n.md`

现在 `PlanningTraceQuery` 额外支持：

- `bucket_size_ns`
- `top_groups_limit`

返回的聚合统计额外带：

- `bucket_size_ns`
- `top_groups_limit`
- `time_buckets`

## 关键知识

### 为什么时间分桶要基于 `last_updated_at_ns`

trace 查询关心的是“这条 trace 最近一次被触达是什么时候”，而不是它第一次出现是什么时候。

如果未来要做活跃趋势、失败趋势、planner 质量回溯，这个时间维度应该和最近活跃语义一致。否则：

- 列表里的 `recent`
- 聚合里的时间桶

会变成两套不同时间含义，后面很难解释。

### 为什么 top-N 要在统计层做，而不是交给调用方自己裁剪

因为如果每个调用方都先拿全量聚合再自己截断：

- 输出成本更高
- CLI 和未来 API 客户端会重复做同样工作
- 不同调用面容易出现不同排序规则

这一步把 top-N 直接放在聚合层，排序规则也固定下来：

- 先按 count 倒序
- count 相同时按 key 字典序

这样结果更稳定。

## 补充知识

时间分桶和时间窗口是两件事：

- 时间窗口决定“查哪一段”
- 时间分桶决定“怎么把这一段聚起来”

这两个维度最好分开设计，不要混成一个参数。

另一个实用点是：

做 top-N 时最好连元信息一起返回，比如本次查询用了什么 `bucket_size_ns`、`top_groups_limit`。这样后面日志、截图或导出的分析结果更容易追溯。

## 验证

执行：

```bash
cargo fmt
cargo test
```

重点验证：

- 聚合统计会生成时间桶
- `top_groups_limit` 会裁剪 path/outcome/grouped/time bucket 统计
- 既有时间窗口、group-by 和 cross-session recent 行为不回归

## 未覆盖项

这次没有做：

- 多尺度 bucket 自动选择
- 趋势对比或环比统计
- 百分比/占比输出
- 持久化的预计算分析索引
