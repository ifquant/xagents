# 0238 覆盖 aggregate 组合输出顺序

## 背景

前一轮把 `trace-search` 的全局输出拆成了：

- `aggregate_stats_lines(...)`
- `aggregate_comparison_lines(...)`

局部维度已经各自有测试，但组合函数还需要一组非空样例来锁住跨维度顺序。否则未来新增或移动 stop-aware 统计时，单个 helper 可能仍然通过，但全局输出顺序已经漂移。

## 本次修改

- 新增 `aggregate_stats_output_lines_include_non_empty_dimensions_in_order`。
- 新增 `aggregate_comparison_output_lines_include_non_empty_dimensions_in_order`。
- 覆盖 resumed append state、resume provenance、plan control kind、resume stop reason、dominant stop reason、confirmation source、dominant confirmation pattern、stop-aware outcome、path/outcome/group/bucket 等维度在组合输出中的相对顺序。

## 取舍

这次只补测试，不改 CLI 行为和 session 聚合语义。

一个小知识点：组合测试不需要覆盖每个维度的所有取值。这里用每个维度一个代表值，目标是锁住“各维度之间的顺序契约”，具体 key 形态继续由各自 helper 的局部测试承担。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli aggregate_
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
