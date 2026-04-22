# 0348 Guard README Schema Bundle Contract

这次继续做大粒度对齐，但目标不是再补新的 schema 字段，而是给 README 本身加回归保护。

前面已经把当前 schema bundle 契约同步到了多层：

- `protocol`：顶层 key、required、property set、top-level shape
- `cli`：pretty-json 输出、schema 命令路径、`--help` 文案
- `README`：当前六个顶层对象和 shape 说明

但 README 这一层一直只有“人工同步”，没有自动守卫。只要后面有人手改 README，把某个 key 写漏、写回旧版本，或者把 `execution_event` / `type = object` 的 shape 说明删掉，代码测试仍然可能全绿。

这次新增测试 `readme_documents_current_schema_bundle_contract()`，直接读取仓库根部的 `README.md`，要求它继续写明：

- 六个当前顶层 key：
  - `execution_event`
  - `planner_context_packet`
  - `tool_call`
  - `tool_result`
  - `session_snapshot`
  - `session_compaction`
- 以及两条 shape 说明：
  - `execution_event` 暴露 `oneOf` variant schema
  - 其余五个 schema 保持 `type = object`

这样这条线现在就从“代码契约”延伸到了“文档契约”：如果 README 再次漂移，CLI 测试会第一时间报出来，而不是等人手工发现。

这片主改动是 `crates/cli` 测试和教程；另外顺手把 `crates/protocol` 里上一轮新增的同类 `assert!` 按 `rustfmt` 结果收了一下，属于非语义格式收尾，不改变协议行为或断言含义。

验证命令：

```bash
cargo test -p xagents-cli readme_documents_current_schema_bundle_contract
cargo fmt --check
cargo test
```
