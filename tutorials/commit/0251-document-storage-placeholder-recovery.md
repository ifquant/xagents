# 0251 记录存储占位路径恢复语义

## 背景

上一轮让 `FileSessionStore` 在读取 state 目录时把“本应是目录但实际是普通文件”的路径当成空目录处理，并且让 `trace-summaries/<session-id>.json` 非普通文件继续走缓存 miss fallback。

README 已经记录了 state 目录结构和基本文件过滤规则，但还没同步这两条新恢复语义。

## 本次修改

- README 明确 `events/`、`trace-summaries/`、`snapshots/<session-id>`、`compactions/<session-id>` 被普通文件占用时，读取侧按空目录处理。
- README 明确 `trace-summaries/<session-id>.json` 不是普通文件时，也会按派生缓存 miss 从 events JSONL 重建。

## 取舍

这次只同步文档，不改运行时代码。

一个小知识点：文件系统恢复策略要写清“路径类型错误”的处理方式。否则维护者只知道文件名过滤规则，不知道目录本身被占用时系统会怎么处理。

## 验证

```bash
rg -n "空目录|不是普通文件|trace-summaries" README.md
git diff --check
```
