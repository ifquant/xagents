# 0247 记录 state 目录恢复规则

## 背景

最近几轮连续收紧了 `FileSessionStore` 的读取边界：

- 过滤非法 session id stem
- 损坏的 trace summary index 回退到 events 重建
- snapshot / compaction 只读取正式编号状态文件
- 目录扫描跳过非普通文件

README 里原来只列出了 `.xagents-state/` 的目录结构，没有说明这些恢复和过滤规则。对后续维护者来说，只看目录树不够判断哪些文件是事实来源、哪些是派生缓存。

## 本次修改

- 在默认 state 目录说明后补充正式文件命名约定。
- 明确 events、trace-summaries、snapshots、compactions 的读取过滤边界。
- 说明 `trace-summaries/<session-id>.json` 是可重建缓存，缺失、旧格式或损坏时会从 events JSONL 重建。
- 同步 trace summary 索引段落，明确损坏索引也会 fallback。

## 取舍

这次只同步 README，不改变任何运行时代码。

一个小知识点：存储目录文档不应该只画树，还要说明“哪些文件会被读”“哪些文件会被忽略”“哪些文件是事实来源”。这能减少后续调试时对缓存文件的误判。

## 验证

```bash
rg -n "20 位数字|派生缓存|trace-summaries" README.md
git diff --check
```
