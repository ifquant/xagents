# 0156: 同步 stop-aware CLI 文档面

这次提交只做文档和提交说明同步，不动 runtime、brains 或 session policy。目标是把 `stop-aware-outcome` 这条已经存在的分析维度，在 README 里的“可用参数”和“comparison 输出”两处补齐，避免用户看到 CLI 实际支持、但文档没写全的漂移状态。

## 为什么要做

`xagents` 里已经有 `trace_stop_aware_outcome`、`stats_stop_aware_outcome_*` 和 `delta_stop_aware_outcome_*` 这些用户可见输出，但 README 的 canonical 参数列表还漏了 `--group-by stop-aware-outcome`，比较输出列表也没把 `delta_stop_aware_outcome_*` 写进去。这个缺口不影响运行，但会让人误以为 CLI 还没支持。

## 改了什么

1. 在 README 的 `trace` / `trace-search` 支持参数列表里补上 `--group-by stop-aware-outcome`。
2. 在 README 的 comparison 输出列表里补上 `delta_stop_aware_outcome_*`。
3. 新增本次提交教程，记录这次文档同步的边界和验证方式。

## 验证

1. `cargo fmt`
2. `cargo test -p xagents-cli --no-run`

## 不包含

1. 不改 stop-aware 的 runtime 逻辑。
2. 不改 brains/session policy。
3. 不新建 CLI 测试 harness；当前 `crates/cli/src/main.rs` 没有现成的轻量 unit-test 模式可直接复用，临时搭一套只为文档同步会把边界拉大。

## 一个小提醒

`trace-search` 这类帮助文档最容易 drift 的地方不是“有没有这个参数”，而是“参数名、输出名、示例是否一致”。如果 CLI 已经打印了新字段，README 里就最好同步把 canonical 列表也更新掉，避免后续排查时来回比对源码和帮助文档。
