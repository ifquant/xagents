# 0368-align-object-lookups-with-entry-helpers

这次提交继续做的是“把已经存在的 entry helper 真正变成默认写法”，对应的是 object schema 这一侧。

前面几轮我们已经有了：

- `object_schema_for_entry(...)`
- `object_schema_type_for_entry(...)`

但仓库里还有两个剩余调用点没有彻底切过去：

1. `protocol` 的 lookup helper 守卫里，object 一侧还在按 `keys_for_shape(...)` 遍历，再用 `object_schema(key)`
2. `cli` 的顶层 shape 守卫里，object 一侧还在先取 `schema_object_for_entry(...)`，再手动 `get("type")`

这两个点都不算 bug，但它们让 object 一侧的消费风格还不够统一。

## 这次改了什么

这次不再新增 helper，而是把剩余调用点全部切到已经存在的 entry API：

- `protocol`:
  - 用 `entries_for_shape(SchemaBundleShape::Object)` 遍历
  - 直接调用 `object_schema_for_entry(...)`
- `cli`:
  - object shape 断言改成直接调用 `object_schema_type_for_entry(...)`
  - 不再手动拿 schema object 再读取 `type`

## 为什么这片值得单独提交

因为 helper 体系是否真正收口，不看“定义了多少 helper”，而看“关键守卫是否都走统一入口”。

如果 object 一侧还长期保留：

- 一部分地方传 entry
- 一部分地方退回 key
- 一部分地方继续手拆 JSON

那 contract API 的主线就还没有真正站稳。

这片的价值就是把 object lookup 和 object shape 守卫继续往同一套入口上拉齐。

## 这次验证

仍然使用最小必要验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，重构后期经常会进入“不是缺 API，而是剩余调用点还没迁完”的阶段。这个阶段虽然每片改动都很小，但对长期一致性很关键。

第二，`entries_for_shape(...)` 往往比 `keys_for_shape(...)` 更适合 contract 守卫，因为它让调用方天然站在 contract entry 的层级上思考，而不是重新回到字符串 key。
