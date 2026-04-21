# 0171 - 校验 trace query 区间边界

## 背景

上一轮已经补了 `--bucket-size-ns 0` 的校验，避免时间分桶除零。继续检查 query 参数后，还剩一类常见误用：区间参数写反。

例如：

- `--planner-rounds-consumed-min 5 --planner-rounds-consumed-max 1`
- `--updated-after-ns 20 --updated-before-ns 10`
- `--compare-updated-after-ns 20 --compare-updated-before-ns 10`

这些参数不会导致崩溃，但会让查询结果静默变空。对 trace 排查来说，这比明确失败更容易误导用户。

## 改动

这次只在 CLI 边界新增校验：

- `planner-rounds-consumed`、`non-consuming-resumed`、`status-answer`、`resumed-append` 的 `min` 不能大于 `max`
- 当前窗口的 `updated-after-ns` 不能大于 `updated-before-ns`
- baseline 窗口的 `compare-updated-after-ns` 不能大于 `compare-updated-before-ns`

README 同步说明这些边界会在 CLI 层校验。

## 入门补充：为什么不让倒置区间返回空结果

空结果有两种可能：

- 查询条件正确，但真的没有匹配 trace
- 查询条件本身写反，导致不可能匹配

对排障工具来说，第二种应该直接报错。这样用户可以先修参数，而不是误以为系统没有相关 trace。

## 验证

本提交本地验证：

```bash
cargo fmt --check
cargo test -p xagents-cli
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
```

另外验证了倒置区间会返回明确错误：

```bash
cargo run -q -p xagents-cli -- trace-search \
  --planner-rounds-consumed-min 3 \
  --planner-rounds-consumed-max 1

cargo run -q -p xagents-cli -- trace-search \
  --updated-after-ns 20 \
  --updated-before-ns 10
```

## 未覆盖项

- 没有改 session crate 的查询匹配语义
- 没有新增 query 字段或 group-by 维度
- 没有改 trace 输出格式
