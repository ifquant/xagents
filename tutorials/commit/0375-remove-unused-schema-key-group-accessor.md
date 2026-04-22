# 0375-remove-unused-schema-key-group-accessor

这次提交做的是一个典型的“后收口”动作：把已经退出主路径、也没有实际调用点的 API 正式删掉。

前面很多轮里，我们一直在把 schema bundle 的消费从 key-based 迁到 entry-based：

- lookup 改成 `entries()` / `entries_for_shape(...)`
- 守卫改成 `require_entry(...)`
- properties / definitions / variants 都补了 entry helper

在这个过程中，`keys_for_shape(...)` 的职责越来越弱，直到现在已经没有活调用点，只剩一个历史遗留入口。

## 这次改了什么

这次直接删除了：

- `SchemaBundle::keys_for_shape(...)`

原因很简单：

1. 当前仓内已经没有任何代码再消费它
2. 它表达的是 key-group 视角，而当前 contract 主线已经明确转到 entry 视角

继续保留它，只会让以后读代码的人误以为“按 shape 取 key 列表”仍然是推荐入口。

## 为什么这片值得单独提交

因为重构如果只新增新入口、不清理旧入口，最后很容易留下“名义上收口了，实际上有两三套接口都还挂着”的状态。

删除不再使用的 accessor，有两个直接好处：

1. 缩小协议层表面积
2. 降低未来新调用点误走旧风格的概率

这类删除动作通常就应该单独成片，因为它的意图很纯：不是新增能力，而是明确退出旧路径。

## 这次验证

最小验证还是三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，API 删除不一定要等到“大版本重构”才做。如果一个接口已经完全退出主路径，而且仓内没有消费者，尽早删掉通常比长期保留更稳。

第二，真正的收口不仅是“新入口都加好了”，还包括“旧入口被明确退休”。否则后续代码很容易又沿着最熟悉的旧接口长回去。
