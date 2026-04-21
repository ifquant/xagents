# 0161 - 给内部 crate 依赖补 package 版本

## 背景

检修时执行：

```bash
cargo package --workspace
```

发现打包失败：

```text
all dependencies must have a version requirement specified when packaging.
dependency `xagents-core` does not specify a version
```

原因是多个 crate 之间使用了纯 `path` 依赖，例如：

```toml
xagents-core = { path = "../core" }
```

这种写法本地开发和测试都没问题，但进入 `cargo package` 时，Cargo 会要求依赖同时具备版本约束。打包后的 manifest 会去掉 `path`，保留 `version`，这样发布包才能表达“依赖哪个版本的内部 crate”。

## 改动

这次把内部 crate 依赖统一提升到 workspace dependency：

```toml
[workspace.dependencies]
xagents-core = { path = "crates/core", version = "0.1.0" }
```

各子 crate 改成：

```toml
xagents-core.workspace = true
```

这样有三个好处：

- 本地仍然使用 workspace 内的 path 依赖
- package manifest 有明确版本
- 后续升级内部 crate 版本时，只需要在 workspace 根部统一改

## 入门补充：为什么 path dependency 也要写 version

Rust workspace 内部开发时，`path` 足够 Cargo 找到源码；但 package/publish 面向的是“源码包之外的世界”。打包后的 crate 不能依赖你机器上的 `../core`，所以 Cargo 需要一个版本号来描述发布后的依赖关系。

常见写法就是：

```toml
my-crate = { path = "../my-crate", version = "0.1.0" }
```

如果依赖很多，把它们放进 `[workspace.dependencies]` 更容易保持一致。

## 验证

本提交应验证：

```bash
cargo fmt --check
cargo metadata --no-deps --format-version 1
cargo package --workspace
cargo test --all-targets --all-features
```

如果 `cargo package --workspace` 后续继续提示某个内部 crate 不存在于 registry，那说明当前 workspace 还没有进入“可逐个 publish”的阶段；但缺少版本约束这个 manifest 级错误已经被本提交修掉。
