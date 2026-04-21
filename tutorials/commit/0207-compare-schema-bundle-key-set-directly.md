# 0207 直接比对 schema bundle key 集合

## 背景

上一轮测试用 `object.len() == 4` 加多次 `contains_key(...)` 来锁住 schema bundle 的公开顶层 key。

这种写法能防回归，但失败信息不够集中：如果 key 改名或新增，测试失败时需要从多个断言里拼出实际 key 集合。

## 本次修改

- 将 schema bundle 顶层 key 测试改成：
  - 收集序列化后 object 的 key
  - 排序
  - 和期望 key 列表做一次 `assert_eq!`

## 取舍

这次只改测试表达方式，不改变 schema bundle、CLI 输出或 README。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-protocol
cargo clippy -p xagents-protocol --all-targets --all-features -- -D warnings
```

