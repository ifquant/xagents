# 0035 add trace window comparison

## 背景

上一提交已经把 trace 审计查询推进到了：

- 时间窗口过滤
- 分桶统计
- top-N 聚合

但如果要做真正的长期分析，还会马上遇到一个更关键的问题：

- 当前窗口和上一窗口相比，哪些 trace 类型在上升或下降？

如果没有对比窗口能力，你只能手工跑两次查询，再自己做差，既慢也不稳定。

## 主要目标

这次只做一件事：

- 给 `trace-search` 增加双时间窗口比较能力，并返回聚合 delta

## 改动概览

主要改动在：

- `crates/session/src/lib.rs`
- `crates/cli/src/main.rs`
- `README.md`

新增教程：

- `tutorials/commit/0035-add-trace-window-comparison.md`

现在 query 可以同时带两组时间边界：

- 当前窗口：`updated_after_ns` / `updated_before_ns`
- 对比窗口：`compare_updated_after_ns` / `compare_updated_before_ns`

`trace-search` 结果会在主 stats 之外，再附带：

- `baseline_stats`
- `delta_path_*`
- `delta_outcome_*`
- `delta_group_*`
- `delta_bucket_*`

## 关键知识

### 为什么比较能力只放在全局聚合层

因为“窗口对比”本质上是分析能力，不是明细浏览能力。

单 session 的 `trace` 子命令主要职责还是：

- 找某条 trace
- 看它的摘要
- 需要时展开详情

而窗口比较天然更适合：

- 跨 session
- 聚合统计
- 趋势判断

所以这一步故意只把比较逻辑接到 `trace-search` 的全局聚合结果，不把单 session 明细接口弄复杂。

### 为什么 delta 直接定义成 `current - baseline`

因为这是最直接、最稳定的基准：

- 正数：当前窗口比基线多
- 负数：当前窗口比基线少
- 0：没变化

先把绝对差值做稳，比一开始就同时塞百分比、比率、环比文案更合理。后面如果要继续做趋势解释，可以在这个基础上扩。

## 补充知识

时间窗口比较里，一个常见坑是：

主窗口和基线窗口的过滤条件不一致。

这次的实现刻意复用了同一套 path/outcome 过滤逻辑，只把时间边界换成另一组 compare 字段。这样两边的比较口径更稳定。

另一个实用点是：

做趋势分析时，baseline stats 不能只给 delta，不给原值。否则后面你很难判断“+3”到底是从 0 到 3，还是从 100 到 103。

## 验证

执行：

```bash
cargo fmt
cargo test
```

重点验证：

- baseline window 能独立筛出另一组 trace
- `path/group` delta 能正确计算正负变化
- 既有 bucket/top-N/时间窗口能力不回归

## 未覆盖项

这次没有做：

- 百分比变化和比率
- 自动生成同比/环比窗口
- 统计显著性或异常检测
- 远程化的分析 endpoint
