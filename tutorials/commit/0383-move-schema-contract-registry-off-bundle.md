# 0383: 把 schema contract registry 从 `SchemaBundle` 身上拿掉

这次继续沿着 schema contract API 做大粒度收口。

前面几轮已经逐步把主语拆清楚了：

- `SchemaBundleKey` 负责 key 级别定位
- `SchemaBundleShape` 负责按 shape 分组
- `SchemaBundleContractEntry` 负责 entry 作用域的 schema 读取
- `SchemaBundle` 更像导出的 schema 数据容器

但还有一组职责残留在 `SchemaBundle` 上：

- `entries()`
- `entry(...)`
- `entry_named(...)`

它们本质上并不操作 bundle 数据，只是在访问顶层 contract registry。

## 这次改了什么

这次把 registry 职责从 `SchemaBundle` 身上拿掉：

- `SchemaBundleContractEntry::all()`
- `SchemaBundleContractEntry::named(...)`

同时让：

- `SchemaBundleKey::entry()`
- `SchemaBundleShape::entries()`

都直接基于 `SchemaBundleContractEntry::all()` 工作，不再经过 `SchemaBundle` 转手。

## 为什么这片值得做

因为如果 `SchemaBundle` 继续挂着这组 registry helper，它在 API 上会同时承担两类职责：

1. 保存导出的 schema 数据
2. 维护 contract registry

这两件事并不是同一层语义。

把 registry 收回到 `SchemaBundleContractEntry` 之后，职责会更清楚：

- 想遍历全部 contract entry：`SchemaBundleContractEntry::all()`
- 想按 key 找 entry：`SchemaBundleKey::entry()` 或 `SchemaBundleContractEntry::named(...)`
- 想读具体 schema：entry / key 再去访问 bundle

## 影响范围

这片改了三块：

1. `protocol` 的 contract registry 定义
2. `protocol` 自己的 contract/schema 测试
3. `cli` 的 schema / README 守卫

没有改 runtime、brains、session，也没有改 README 文案。

## 做完之后的结果

现在 `SchemaBundle` 已经更接近一个纯数据容器了，不再顺手挂着 contract registry API。整条 schema contract 主线也更一致：

- registry 在 contract entry
- 主语在 key / shape / entry
- 数据在 bundle

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
