# 0374-derive-schema-key-groups-from-contract-entries

这次提交继续做的是把 schema bundle 顶层 contract 的“信息源”真正收口到一处。

在前面的几轮里，仓库已经基本形成了这样的方向：

- `SchemaBundleContractEntry` 是顶层 contract 的一等表达
- 测试和 CLI 守卫也越来越多通过 entry helper 消费 contract

但 `protocol` 里仍然保留着另一套并行事实来源：

- `SCHEMA_BUNDLE_TOP_LEVEL_KEYS`
- `SCHEMA_BUNDLE_VARIANT_SCHEMA_KEYS`
- `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS`

也就是说，虽然调用侧已经逐步往 entry 语义迁了，但底层仍然在维护两份顶层 contract：

1. entry 列表
2. key 数组列表

这就是典型的双轨来源。

## 这次改了什么

这次把 `top_level_keys()` 和 `keys_for_shape(...)` 改成直接从 `SCHEMA_BUNDLE_CONTRACT` 派生：

- `top_level_keys()` 直接遍历 `entries()`
- `keys_for_shape(...)` 直接遍历 `entries_for_shape(...)`

因此不再需要另外维护三组独立的 key 数组常量。

同时把依赖这些返回值的 `protocol` / `cli` 断言同步调整到新的返回类型。

## 为什么这片值得单独提交

因为这不是普通的“重命名”或“代码美化”，而是在收一个真正的结构性风险：同一个 contract 有两份平行定义。

双轨来源短期内不一定出 bug，但长期一定增加维护负担：

- 新增一个顶层 schema 时，必须记得改两份地方
- 顺序或分组一旦漂开，测试会开始出现绕路式失败

把 key group 派生回 entry contract 后，顶层事实来源终于只剩一处。

## 这次验证

最小验证保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，很多代码库里“看起来只是方便访问”的常量数组，实际上会悄悄演变成第二份事实来源。只要它和主 contract 保存的是同一层信息，就值得警惕。

第二，真正的一致性往往不是“调用方都对齐了”就结束，而是“底层也只剩一个源头”。否则上层写得再统一，底层还是会慢慢漂回双轨。
