# 0343 Sync README Schema Bundle Contract

这次不是继续往 `protocol` / `cli` 里碎片化补测试，而是把前面已经落地的一整条 schema bundle 契约，正式同步回 README 和 CLI 命令说明。

前面的多片提交已经把 `schema` 这条线补得比较完整了：

- `protocol` 侧锁住了 `SchemaBundle` 的顶层属性、必填字段和属性集合
- `cli` 侧锁住了 pretty-json 顶层对象存在性、shape，以及关键子 schema 字段可见性

但 README 里还留着两处落后描述：

1. 顶部能力摘要里漏写了 `planner_context_packet`
2. `cargo run -p xagents-cli -- schema` 那段只列了顶层 key，没有把当前约定的顶层 schema shape 写清楚
3. CLI `schema` 子命令注释还是一句过于宽泛的 “Print the JSON schema bundle to stdout.”

这次同步后，README 明确说明：

- 当前导出的 schema bundle 是：
  - `execution_event`
  - `planner_context_packet`
  - `tool_call`
  - `tool_result`
  - `session_snapshot`
  - `session_compaction`
- 其中：
  - `execution_event` 通过 `oneOf` 暴露 variant schema
  - 其余五个顶层 schema 都保持 `type = object`

同时 CLI `schema` 子命令的说明也改成更贴近当前现状的表述：它打印的是 execution / planner / tool / session 几类 schema 组成的 pretty JSON bundle。

这样后续阅读 README 的人，不需要翻测试代码，也能先知道这条协议线当前对外暴露的顶层契约是什么。

这片只改 README、CLI 命令注释和教程，不改任何运行时或协议代码。

验证命令：

```bash
rg -n "planner context packet|schema bundle|execution_event|planner_context_packet|session_compaction" README.md
cargo test
```
