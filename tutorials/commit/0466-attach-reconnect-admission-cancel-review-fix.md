## 背景

`0465` 已经把 attach/reconnect admission 从统一 boundary inspection 里单独投影出来了，但 code review 随后指出一个覆盖缺口：`Cancelled(...)` 这条 admission 分支只测到了 persisted cancelled 的普通场景，没有直接测 live-cancelled，也没有测 live-cancelled 和 persisted-cancelled 重叠时的结果。

这种问题不会马上让实现错误，但会让后续重构时更容易把 `live_generation` 或 persisted cancel reason 弄丢。

## 主要目标

这次 review fix 只补测试，不改生产语义：

- 补 pure live-cancelled attach/reconnect admission 测试
- 补 live-cancelled + persisted-cancelled overlap 测试

## 改动概览

- 在 `crates/runtime/src/lib.rs` 里新增两条 focused runtime tests
- 第一条锁住 live-only cancelled admission 仍然返回 `live_generation: Some(...)`
- 第二条锁住 overlap 场景仍然优先保留 persisted snapshot 的精确 cancel reason，同时不丢 live generation

## 关键知识

当一个 API 是对下层统一视图的“投影”时，测试不能只测投影本身的 happy path，还要测它会不会把下层已经修好的优先级问题重新带回来。

这里就是一个典型例子：

- 下层 unified boundary inspection 已经修过 persisted cancel reason 优先级
- attach/reconnect admission 是建立在它之上的新投影
- 所以投影层也必须单独锁住相同的 overlap 语义

## 补充知识

测试 overlap state 时，一个很稳的办法是手动构造这两个来源：

- 先造 live registry 里的 cancelled state
- 再写一个 persisted cancelled snapshot

这样能直接命中最容易退化的优先级分支，而不需要依赖更长的运行链路去“顺便碰到”它。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有改 attach/reconnect admission 的生产逻辑
- 这次没有新增 CLI reconnect 行为
- 这次没有进入 bridge / remote protocol
