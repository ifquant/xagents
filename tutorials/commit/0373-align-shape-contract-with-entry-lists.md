# 0373-align-shape-contract-with-entry-lists

这次提交继续做的是把 schema bundle contract 的“自检测试”也拉回 entry 语义，而不是先把 entry 再降级成 key 列表。

前面几轮已经建立了比较清晰的主线：

- contract 入口是 `SchemaBundleContractEntry`
- 主要守卫通过 `require_entry(...)` 进入
- object / variant / definition 的消费都优先走 entry helper

但 `schema_bundle_shape_contract_matches_top_level_keys` 这条测试还保留着旧思路：

1. 从 `entries_for_shape(...)` 拿 entry
2. 再把 entry 映射成 key
3. 再去和 `keys_for_shape(...)` 比较

这说明测试虽然名义上在验证 entry contract，实际仍然在依赖“先降级成 key 再比较”的路径。

## 这次改了什么

这次把这条 shape contract 测试继续拉回 entry 视角：

- `variant_entries` 直接和 `require_entry("execution_event")` 组成的 entry 列表比较
- `object_entries` 直接和五个 object schema 的 entry 列表比较
- 对 `execution_event` / `tool_call` 的 shape 断言，也改成直接用 `require_entry(...).shape`

保留了和 `top_level_keys()` 的对照检查，但不再让 variant/object 的核心断言绕一圈回到 key 列表。

## 为什么这片值得单独提交

因为 contract 测试不只是验证结果，还在定义“我们默认站在哪个抽象层级上看协议”。

如果 shape contract 这条测试自己还一直走 key list 思路，那仓库就会一直给人一个信号：entry 只是中间产物，key 才是真正的一等入口。现在把它改成直接比较 entry 列表，就是在明确反过来的方向：

- key 仍然存在
- 但 contract 的主语已经是 entry

## 这次验证

最小验证保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，测试里的“中间映射”往往会泄露真实的设计重心。你如果总是把 entry 先转成 key 再比较，长远上就等于在告诉维护者：真正重要的是 key，而不是 entry。

第二，重构后半段一个很重要的动作，就是把这种“看似无害的中间降级”一点点去掉。因为真正稳定抽象层次的，往往就是这些测试写法。
