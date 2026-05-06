# 0536 schema bundle remote control contracts

这次提交处理的是 Phase 39 里很典型的一类“表层适配补课”：runtime 和 CLI 已经能读 remote control contract 了，但 protocol 的 schema bundle 还停在旧的六个顶层对象，没有把这些已经稳定下来的 remote control contract 正式导出来。

## 为什么这一步现在该做

前面的 Phase 37 和 Phase 39 已经把几层东西做出来了：

- core 里有稳定的 remote control transport-neutral types
- runtime 里有 manager-side admission / registry / snapshot / forwarding shell
- CLI 里已经有只读的 `remote-snapshot` 和 `remote-request`

如果 schema bundle 还只导出老的六项：

- `execution_event`
- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`

那就会出现一个很别扭的状态：

- Rust 类型已经稳定
- CLI 局部 adapter 已经稳定
- 但正式 protocol/schema surface 还看不见这条 contract

这会让后续 bridge / protocol consumer 只能靠源码猜，而不是靠明确的 schema bundle。

## 这次改了什么

### 1. 扩展 schema bundle 顶层 contract

这次在 `crates/protocol/src/lib.rs` 里把以下 remote control contract 追加进了顶层 bundle：

- `remote_control_request_envelope`
- `remote_control_response_envelope`
- `remote_control_cancel_envelope`
- `remote_control_request_record`
- `remote_control_session_snapshot`

注意这里是“追加”，不是插到中间。

这样做的好处是：

- 继续保留 `execution_event` 作为第一个顶层键
- 继续保留原六个既有 contract 的相对顺序
- 降低对现有输出顺序测试的无意义扰动
- 让扩容成本集中在新增 contract 本身，而不是扩散到所有旧断言

### 2. 测试从“按索引找 schema”改成“按 key 找 schema”

这次真正容易出问题的地方，不是新增五个 remote control schema，而是很多测试以前默认：

- `SCHEMA_BUNDLE_CONTRACT[0]` 就是 `execution_event`
- `[1]` 就是 `planner_context_packet`
- `[5]` 就是 `tool_result`

这种写法一旦 bundle 扩容，非常脆。

所以这次顺手把相关 schema tests 收口成按 `key_str()` 查 contract entry。这样以后顶层再扩，也不会让一串和语义无关的索引断言一起炸掉。

### 3. 给 remote control contract 补 focused schema assertions

这次没有只满足于“顶层 key 在列表里”，还补了更具体的检查：

- `remote_control_request_envelope` 至少要暴露 `request_id / session_id / actor_role / kind / target / payload`
- `remote_control_request_record` 至少要暴露 `state / boundary / resolution_summary / cancelled_by / cancel_reason`
- `remote_control_session_snapshot` 至少要暴露 `boundary / control_request / requests`

这样它们不只是“有一个 schema”，而是真正被当成 first-class contract 看待。

## 这里真正重要的工程点

### 1. CLI 能读，不等于 protocol 已经暴露

很多项目会出现一种错觉：只要 CLI 能打印 JSON，这个 contract 就算公开了。

其实不是。

CLI 只是一个 consumer。真正的 protocol 暴露，应该体现在：

- bundle 顶层是否正式包含它
- schema tests 是否把它当作 contract guard
- README 是否把它列进正式说明

这一步做的就是把这三件事补齐。

### 2. 扩容 contract 时，优先把测试从“位置耦合”改成“语义耦合”

位置耦合的测试很省事，但非常脆。

这次如果只是把 remote control schemas 加进去，而不先改掉那些 `[3] / [4] / [5]` 式断言，后面每次 contract 扩容都会在测试层制造大量噪音。

更稳的办法是：

- 顶层键集合仍然做严格相等校验
- 具体语义检查改成按名字找 entry

这样既保持 contract 严格，又降低无谓脆弱性。

## 这次怎么验证

我跑过：

```bash
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli --bin xagents-cli
cargo fmt --check
git diff --check
```

## 一个补充知识点

当一个 schema bundle 既承担“公共协议清单”又承担“CLI 输出源”的职责时，最稳的扩容方式通常不是“把新字段插到逻辑上最顺的位置”，而是：

1. 保持老的高频关键键顺序稳定
2. 把新 contract 追加到后面
3. 用 key-based tests 守语义，而不是用 index-based tests 守位置

这样用户可见输出、测试稳定性、和 contract 严格性，三者可以同时兼顾。
