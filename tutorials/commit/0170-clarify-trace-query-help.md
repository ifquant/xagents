# 0170 - 补清 trace query 帮助并校验时间桶

## 背景

`trace` 和 `trace-search` 已经支持很多 query 维度，但 CLI help 里大部分参数只有名字，没有解释。对新用户来说，`--group-by`、`--sort`、`--bucket-size-ns`、`--compare-updated-*` 和 `dominant-*` 这类参数很容易被误解成普通筛选器。

这轮检查还发现一个真实行为风险：`bucket_size_ns` 如果传 `0`，session 聚合在计算时间桶时会发生除零。这个问题不应该只靠文档规避。

## 改动

这次做了三类收口：

- 给 `trace` / `trace-search` 的主要参数补充 clap help 文案
- 给 `trace-search` 增加 after-help，说明它搜索的是 state 目录下所有 session，并说明 compare 窗口是 baseline 统计
- 在 CLI 层拒绝 `--bucket-size-ns 0`，并在 session 聚合层防御性跳过 0，避免直接调用库 API 时 panic

README 也同步说明 `--bucket-size-ns` 必须大于 `0`。

## 入门补充：filter、group-by、bucket 的区别

这三个概念容易混在一起：

- filter 决定哪些 trace 被纳入结果，例如 `--path model`
- group-by 决定如何统计这些结果，例如 `--group-by path-outcome`
- bucket 决定是否按 `last_updated_at_ns` 切时间窗口，例如 `--bucket-size-ns 60000000000`

`bucket-size-ns` 是一个窗口大小，不是时间戳本身，所以不能是 `0`。

## 验证

本提交本地验证：

```bash
cargo fmt --check
cargo test -p xagents-cli
cargo test -p xagents-session --lib aggregate_stats_support_time_buckets_and_top_n
cargo clippy -p xagents-cli -p xagents-session --all-targets --all-features -- -D warnings
cargo run -q -p xagents-cli -- trace-search --help
```

另外验证了：

```bash
cargo run -q -p xagents-cli -- trace-search --bucket-size-ns 0
```

会返回明确错误，而不是进入查询逻辑。

## 未覆盖项

- 没有改 trace summary/query 输出字段
- 没有改 runtime / planner / brains 行为
- 没有新增 query 维度或复合 group-by
