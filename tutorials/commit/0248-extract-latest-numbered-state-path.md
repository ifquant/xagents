# 0248 抽出 latest numbered state path

## 背景

上一轮把 snapshot / compaction 的读取过滤收紧到 `20 位数字 + .json`，并跳过非普通文件。实现上，snapshot 和 compaction 两段扫描逻辑仍然重复：

- 目录不存在则无最新状态
- 跳过非普通文件
- 跳过非编号状态文件
- 选择文件名最大的状态文件

这类重复逻辑后续容易一边改了另一边漏掉。

## 本次修改

- 新增 `latest_numbered_state_path(...)`。
- snapshot 和 compaction 恢复路径都复用这个 helper。
- 保持现有恢复语义不变：合法编号 `.json` 损坏仍然报错，旁路文件和目录仍然跳过。

## 取舍

这次是行为保持的重构，不新增测试。已有 `resume_ignores_non_state_snapshot_and_compaction_files` 同时覆盖 snapshot 和 compaction 两条路径，能保护这个抽取后的共享逻辑。

一个小知识点：当两条读取路径共享同一套文件格式约定时，把过滤和排序规则收敛成一个 helper，可以避免未来安全修复只落到其中一条路径。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session resume_ignores_non_state_snapshot_and_compaction_files
cargo test -p xagents-session
cargo clippy -p xagents-session --all-targets --all-features -- -D warnings
git diff --check
```
