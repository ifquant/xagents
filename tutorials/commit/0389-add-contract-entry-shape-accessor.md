# 0389 add contract entry shape accessor

这次提交继续把 schema bundle contract 的主语收口到 `SchemaBundleContractEntry` 本身。

前面几轮已经把：

- 固定 entry 常量
- key 到 entry 的 typed 派发
- 字符串名字到 entry 的解析
- entry 自己的名字访问

都逐步拉回到了 `SchemaBundleContractEntry` 语义里。但 `shape` 这一层还残留着一种不对称写法：调用方手里明明拿的是 entry，却还是直接访问 `entry.shape` 这个裸字段。

这类写法虽然没错，但会让 entry 又退回成一个“装数据的公开 struct”，而不是稳定的一等 contract API。

所以这次改动很简单：

1. 给 `SchemaBundleContractEntry` 增加 `shape()` 访问器
2. 让 `SchemaBundleShape::entries(...)`、protocol 测试、CLI 测试都统一改成走 `entry.shape()`
3. 顺手补两条对称断言，明确 `SchemaBundleContractEntry::EXECUTION_EVENT.shape()` 和 `SchemaBundleContractEntry::TOOL_CALL.shape()` 会返回正确的 shape

这样一来，contract entry 现在至少在这几个核心维度上已经比较对称了：

- `key_str()`
- `shape()`
- `schema(...)`
- `schema_object(...)`

调用方如果已经拿到 entry，就不必再回头碰内部字段。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
