# 0533 CLI pending approval `request_id` thin adapter

这次提交处理的是一个很表层、但很容易悄悄把语义做偏的点：CLI 的 `approve` / `deny` 命令，应该只是 runtime command family 的薄适配层，而不是自己固化一套“只靠 `session_id + call_id` 找 pending approval”的旧路径。

## 这次为什么要改

前面的主线已经把 pending approval 的稳定 identity 做成了 `request_id`：

- runtime 进入 waiting approval 时会生成 `request_id`
- snapshot / resume 会保留它
- selector-based runtime command 和 remote control contract 也都已经优先使用它

如果 CLI 还只吃 `call_id`，那它虽然“能用”，但会在两点上落后于主线：

1. CLI 不再是 thin adapter，而是偷偷退回旧 helper 语义。
2. 用户明明已经能从 `resume` 看见更稳定的 request identity，却没法把它原样传回控制命令。

所以这次不改 runtime 语义，只把 CLI adapter 跟上。

## 这次改了什么

改动集中在 `crates/cli/src/main.rs`：

### 1. `approve` / `deny` 增加可选 `--request-id`

命令形式现在变成：

```bash
xagents-cli approve <session-id> <call-id> --request-id <request-id> --profile coding-default
xagents-cli deny <session-id> <call-id> --request-id <request-id> --reason "..." --profile coding-default
```

其中 `--request-id` 是可选的：

- 有它时，CLI 会把它写进 `PendingToolApprovalCommandSelector`
- 没有时，继续保持兼容路径，selector 里的 `request_id = None`

也就是说，这次不是推翻旧命令，而是把 CLI 对齐到已经存在的 selector contract。

### 2. `resume` 现在会打印 `pending_request_id`

如果当前 pending approval 已经带有稳定 request identity，`resume` 输出会补一行：

```text
pending_request_id=...
```

这样用户不需要自己翻 JSONL 或 snapshot，就能把这个值直接拷回 `approve` / `deny --request-id ...`。

### 3. 测试一起补齐

这次补的是 CLI 自己的 adapter 测试，而不是重新测试 runtime：

- command builder 会把 `request_id` 正确塞进 selector
- `resume` 输出会在有值时打印 `pending_request_id=...`
- 原来的 session-handle 输出格式保持不变

## 这里真正重要的工程点

### 1. “薄适配层”不是少写代码，而是不重复定义语义

CLI 如果自己重新解释 pending approval 的定位规则，就会和 runtime、remote control contract、future transport adapter 三边漂移。

这里正确的做法是：

- CLI 只组装 selector
- runtime 继续负责 request-id-first / call-id-fallback 的真实解析

这样之后如果解析规则继续演进，CLI 不需要再跟着复制逻辑。

### 2. 稳定 identity 一旦落地，就应该尽量贯通到用户入口

很多系统会把“更稳定的内部 ID”只停在库层，结果外部入口还逼用户继续用旧键。这样表面上兼容，实际上会让新 contract 永远吃不到。

这次的做法是：

- 旧入口 `<call-id>` 保留
- 新 identity `--request-id` 被动暴露

这是比较稳的渐进式升级方式。

## 这次怎么验证

我跑过：

```bash
cargo test -p xagents-cli --bin xagents-cli
cargo fmt --check
git diff --check
```

## 一个补充知识点

Clap 里把一个参数做成“可选但有明确名字”的常见方式，就是：

```rust
#[arg(long)]
request_id: Option<String>
```

这和位置参数不同：

- `call_id: String` 还是强制位置参数
- `request_id: Option<String>` 则会变成 `--request-id ...`

这种组合很适合“保留旧命令骨架，但给新 contract 加稳定选择键”的场景。
