# 0003 将仓库改名为 xagents 并配置远端发布

## 背景

仓库原先目录名是 `my_agents`，但当前产品方向更适合使用 `xagents` 这个更短、更明确的名称。既然本地目录名要切换，仓库内引用路径、crate 名称、CLI 名称和默认状态目录也应同步收敛，否则后续文档、命令和构建产物都会混用新旧名字。

同时，这次还需要把远端仓库指向正式地址：

- `https://github.com/ifquant/xagents.git`

## 主要目标

这次改动的目标是：

- 把本地目录从 `my_agents` 改成 `xagents`
- 修正仓库内部所有关键路径和名称引用
- 将 Rust crate 名称统一到 `xagents-*`
- 把 CLI 名称和默认状态目录改成 `xagents`
- 配置 git remote，并把当前仓库推送到 GitHub

## 改动概览

这次完成的改动包括：

- 目录重命名：`my_agents` -> `xagents`
- 文档更新：
  - `AGENTS.md`
  - `notes/*.md`
  - `tutorials/commit/0001-*.md`
  - `tutorials/commit/0002-*.md`
- Rust 包名更新：
  - `my-agents-*` -> `xagents-*`
- Rust 代码导入更新：
  - `my_agents_*` -> `xagents_*`
- CLI 标识更新：
  - 命令名改为 `xagents`
  - 默认状态目录改为 `.xagents-state`

## 关键知识

目录名改动如果只改文件夹本身，而不改包名和文档，后续会出现三类问题：

- 文档路径失效
- Rust crate 名称和导入不一致
- CLI 默认状态目录继续落到旧命名空间

因此像这类“仓库级命名切换”，最好一次把目录、文档、crate 名和入口标识都改完，避免长期混用。

## 补充知识

1. Rust 包名里可以使用连字符，例如 `xagents-runtime`，但源码中的导入路径会自动变成下划线形式，也就是 `xagents_runtime`。这也是为什么这次既要改 `Cargo.toml`，也要改 `use ...` 导入。

2. 在第一次提交和推送新仓库时，如果本地仓库还没有任何历史，最稳妥的流程通常是：先把所有仓库内名字改干净，再一次性 `git add`、`git commit`、`git remote add origin ...`、`git push -u origin main`。这样远端第一版历史就不会带着旧目录名。

## 验证

这次应验证：

- `cargo test`
  - 确认 crate 改名后依赖与导入仍然全部通过
- `git remote -v`
  - 确认远端地址为 `https://github.com/ifquant/xagents.git`
- `git push -u origin main`
  - 确认当前分支已推送到远端

## 未覆盖项

这次不涉及：

- 新功能实现
- 外脑接口扩展
- 子 agent 新阶段能力
- daemon / RPC / GUI
