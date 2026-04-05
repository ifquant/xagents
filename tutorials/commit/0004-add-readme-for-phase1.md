# 0004 为 xagents 增加对外 README

## 背景

在完成 Rust Phase 1 workspace 和最小 runtime 闭环之后，仓库里已经有了不少内部材料：

- `AGENTS.md`
- `notes/` 里的研究和架构文档
- `crates/` 里的实际代码
- `tutorials/commit/` 里的内部教程

但对外还缺一个最基本的入口文件。没有 `README.md`，后来者很难快速判断这个仓库到底是什么、现在做到哪一步、应该从哪里开始读，也不知道怎么验证最小闭环。

## 主要目标

这次改动的目标是补一份对外可读的 `README.md`，让后来者能在几分钟内理解：

- `xagents` 的定位
- 当前 Phase 1 已完成的内容
- 仓库目录结构
- 如何运行测试和 CLI
- 当前还没做的边界
- 接下来应该从哪里继续推进

## 改动概览

这次新增了 `README.md`，主要包含以下几类内容：

- 项目定位：`xagents` 是 Rust multi-agent runtime，不只是 coding agent
- 当前状态：已经具备最小闭环、工具、session 和 schema 导出
- 仓库结构说明：`crates/`、`notes/`、`tutorials/commit/` 等目录作用
- 快速开始：`cargo test`、`cargo run -p xagents-cli -- ...`
- 当前边界：哪些能力已经做了，哪些还没有做
- 推荐阅读顺序与下一步方向

## 关键知识

`README.md` 和内部设计文档的作用不同：

- `README.md` 是面向第一次进入仓库的人
- `notes/*.md` 是面向已经决定继续实现的人

如果 README 一开始就把人直接扔进 `notes/rust-port-plan.md`，进入成本还是很高。所以 README 最重要的工作不是“把所有细节都讲完”，而是给出一张清晰地图，让人知道仓库的主线和入口。

## 补充知识

1. 对这种“平台骨架已落地、产品面尚未展开”的仓库，README 最应该强调的是“当前实现边界”。这样可以减少后来者误以为已经有完整 CLI、真实外脑或多代理完整产品面的风险。

2. 快速开始里最好优先放真实可跑的命令，而不是未来规划命令。像 `cargo test`、`cargo run -p xagents-cli -- run ...` 这种已经能执行的命令，比写一堆后续打算支持的命令更有用。

## 验证

这次 README 依赖以下真实能力和命令：

- `cargo test`
  - 用于确认 workspace 当前能通过测试
- `cargo run -p xagents-cli -- --help`
  - 用于确认 CLI 名称、命令和状态目录参数
- `cargo run -p xagents-cli -- schema`
  - 用于确认 schema 导出能力已存在

## 未覆盖项

这次只补了仓库入口文档，没有做：

- 新 runtime 能力
- 新工具
- 新 brain adapter
- daemon / RPC
- richer CLI / TUI
