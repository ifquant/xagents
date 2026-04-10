# 0030 add trace summary filtering and sorting

## 背景

上一提交已经把 planning trace summary 持久化到了 `trace-summaries/<session-id>.json`。

但如果 CLI 还是只能把所有 trace 全量列出来，这个索引的价值只发挥了一半。真正有用的浏览行为通常是：

- 我只看 `knowledge` 路径
- 我只看 `message_merged` 或 `tool_failed`
- 我想先看最近活跃的 trace
- 我想先看事件数最多的 trace

所以这一步补的是“查询视图”，不是新的底层存储。

## 主要目标

这次只做一件事：

- 让 `xagents trace <session-id>` 能基于已持久化的 summary 索引做最小过滤和排序

## 改动概览

主要改动在：

- `crates/session/src/lib.rs`
- `crates/cli/src/main.rs`
- `README.md`

新增教程：

- `tutorials/commit/0030-add-trace-summary-filtering-and-sorting.md`

CLI 现在支持：

```bash
xagents trace <session-id> --path knowledge
xagents trace <session-id> --outcome message_merged
xagents trace <session-id> --sort recent
xagents trace <session-id> --sort events
```

## 关键知识

### 为什么“最近活跃”顺序要写进索引维护逻辑

如果只是把 summary 当成一个无序集合，那么每次想按最近活跃排序时，还是得重新扫描原始事件流。

这次的做法更直接：

- 某条 trace 收到新事件时
- 先找到它的 summary
- 更新后把它移动到 summary 列表尾部

这样索引本身就携带了“最近被触达”的顺序信息。CLI 要做 `recent` 排序时，只需要反转列表，不需要回看原始事件。

### 为什么旧 session 也能工作

因为 `session` crate 现在有两条路径：

- 新 session：增量维护 summary 索引
- 旧 session：如果索引缺失，就从事件流重建 summary，并且按事件触达顺序恢复“最近活跃”排序

这保证了行为兼容，而不是强制一次性迁移历史数据。

## 补充知识

做二级索引时，一个常见错误是：

只缓存“字段值”，却不缓存“最常用的浏览顺序”。

结果是过滤变快了，排序还是慢。很多时候，顺序信息本身就是索引的一部分。

另一个实用原则是：

如果 CLI 已经有了轻量摘要层，就不要默认把“详情查询”逻辑混进去。列表负责筛选，详情负责展开，职责越清楚，后续越容易扩分页和远程 API。

## 验证

执行：

```bash
cargo fmt
cargo test
```

重点验证：

- trace summary 缺失索引时仍能从事件流重建
- 重建后的 summary 顺序符合最近活跃逻辑
- CLI 对 summary 的过滤和排序编译通过且不引入回归

## 未覆盖项

这次没有做：

- 多条件复合查询语法
- 分页和游标
- 跨 session 检索
- 更细粒度的时间戳排序
