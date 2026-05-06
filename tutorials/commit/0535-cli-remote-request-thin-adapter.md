# 0535 CLI `remote-request` thin adapter

这次提交继续推进 Phase 39，但还是坚持一个原则：先做只读 adapter，不做 remote mutate。

新增命令：

```bash
xagents-cli remote-request <request-id>
```

它会把 runtime 里已经登记过的 `RemoteControlRequestRecord` 直接 pretty-print 成 JSON。

## 为什么这一步要做

上一条 `remote-snapshot` 已经把 session 级的 manager observation 暴露出来了，但它解决的是：

- 某个 session 当前 remote-control boundary 是什么
- 这个 session 上有哪些 request records

它不适合处理另一个很常见的问题：

- 我已经拿到了某条 `request_id`，现在只想精确看这条 request record 自己的 lifecycle

runtime 本身已经有现成 registry lookup：

- `inspect_registered_remote_control_request(&request_id)`

所以这次最合理的下一刀，不是直接做 forward/mutate，而是把这个 registry 读面薄薄地接到 CLI。

## 这次改了什么

### 1. 新增 `remote-request` 子命令

命令形式很简单：

```bash
cargo run -p xagents-cli -- remote-request <request-id>
```

CLI 不接受额外 target/payload 参数，也不尝试帮你 forward 任何东西。它只是：

1. 读取 `request_id`
2. 调 runtime 的 registry lookup
3. 把 `RemoteControlRequestRecord` pretty-print 到 stdout

### 2. 继续保持 thin adapter

这次没有新建 CLI 自己的 view model，也没有把 request lifecycle 重新翻译成另一套文本协议。

原因很简单：`RemoteControlRequestRecord` 本身就是已经稳定下来的 transport-neutral contract。这个阶段最不该做的事情，就是让 CLI 再包装一层自己的专用格式。

### 3. 明确和 `remote-snapshot` 的分工

现在 CLI 里这两条只读命令的职责区分已经比较清楚了：

- `remote-snapshot <session-id>`
  - 看 session 级整体视图
  - 看 boundary / control request / request 列表

- `remote-request <request-id>`
  - 看单条 request record
  - 做 registry 调试和 lifecycle 精确定位

这能避免后面把所有问题都塞进一条命令里。

## 这里真正重要的工程点

### 1. 观察面应该按“聚合视图”和“精确索引”分层

如果只有 `remote-snapshot`，你能看到很多东西，但对“已知 request_id 的精确复查”不够直接。

如果只有 `remote-request`，你又会失去 session 上下文。

这两层并排存在，才是更稳定的读面结构：

- session 级聚合
- request 级精确索引

### 2. read-only adapter 也要避免偷偷扩语义

这次最容易犯的错误，其实是顺手把 `remote-request` 做成：

- “如果没找到就自动 forward”
- “如果状态是 admitted 就自动继续解释下一步”
- “顺手把 cancel/attach 也并进来”

这些都会让只读 adapter 悄悄变成 mutate surface。

所以这里故意保持最窄：

- 找到就输出 record
- 找不到就报错

这样边界最清楚。

## 这次怎么验证

我跑过：

```bash
cargo test -p xagents-cli --bin xagents-cli
cargo fmt --check
git diff --check
```

这次补的 focused tests 主要覆盖：

- help 文案里有 `remote-request`
- request record pretty JSON 能 round-trip
- 已登记 request 能被命令读出来
- 不存在的 `request_id` 会返回明确错误

## 一个补充知识点

当一个 CLI 只是 runtime registry 的只读 adapter 时，最稳的失败语义通常不是“返回空 JSON”，而是直接返回错误。

原因是：

- 空 JSON 很难区分“真空对象”和“没找到”
- 错误消息可以直接保留 lookup key

比如这次的错误就是：

```text
remote control request <request-id> not found
```

这对定位问题比静默空输出更有用。
