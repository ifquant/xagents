# 0001 建立 xagents 多代理协作规则

## 背景

`xagents` 当前是一个刚初始化的 git 仓库，工作树里暂时只有 `claude-code-tangtao.tar.gz` 这个原始归档文件，还没有把自己的正式实现源码展开出来。与此同时，它的产品目标已经很明确：不是只做 coding agent，而是要构建一个可扩展的多 agents 平台，并且能够通过外挂不同“外脑”形成领域 agents。

如果没有一份贴近真实目标的规则，后续 AI 很容易犯两类错误：

- 把它误判成“只有归档的临时研究目录”
- 把它误判成“只需要复刻一个 coding CLI”

## 主要目标

这次提交的目标是为 `xagents` 建立第一版 `AGENTS.md`，让后续协作者同时理解两件事：

- 当前仓库事实：源码还未正式展开，只有归档和研究入口
- 当前产品方向：要做多 agents 平台，并参考 `claude-code-best`、`claw-code`、`openclaw`

## 改动概览

这次改动完成了两件事：

- 新增仓库级 `AGENTS.md`，明确当前仓库仍处于“产品方向已明确，但正式源码未展开”的阶段
- 建立 `tutorials/commit/` 规则，并用本文件作为后续提交教程的示例

`AGENTS.md` 里重点约束了这些内容：

- 先确认工作目标是在归档、研究文档、解包后的参考代码，还是未来的正式实现目录
- 默认不要覆盖、删除、重打包原始 `claude-code-tangtao.tar.gz`
- 需要分析归档时先用 `tar -tzf` 查看，再决定是否解包
- 不要把 `xagents` 限制成单一 coding agent，而要优先围绕多 agents 编排与外脑接入来设计
- 明确把 `claude-code-best`、`claw-code`、`openclaw` 作为参考实现来源
- 每次完成一个清晰功能片段后，写教程、写高信息量提交信息，然后直接提交

## 关键知识

这种仓库最容易出现的错误，是把“文件里有源码”误解成“当前目录就是源码仓”。这两者差别很大：

- 如果源码还在压缩包里，仓库根目录就没有真实的构建入口、测试入口和源码子模块关系
- 这时写 `npm test`、`cargo test` 或某种格式化命令，往往是猜测，不是事实
- 正确做法是先核对目录状态，再把规则写成当前真实阶段能成立的版本

另一个关键点是“参考实现”和“目标实现”不是一回事。`xagents` 可以参考别人的 agent harness、工具组织方式、工程结构与扩展机制，但最终要形成的是你自己的多 agents 平台边界，而不是无差别拼接别人的代码风格和目录设计。

还有一个关键点是“子目录规则覆盖父规则”。如果将来把归档解压到某个子项目里，而且该子项目自带 `AGENTS.md`，那么后续改动应以子项目本地规则为准，而不是继续只看仓库根目录这份规则。

## 补充知识

1. `tar -tzf some.tar.gz` 的作用是“只列出归档内容，不解压”。在这种既有研究材料、又准备衍生新实现的仓库里，这通常比直接 `tar -xzf` 更稳妥，因为你能先看到目录结构，再决定解压位置和后续整理方式。

2. 给 AI 写约束时，既要写“当前真实状态”，也要写“真实产品目标”。只写现状，模型会把项目缩成档案目录；只写愿景，模型会脑补出一个还不存在的源码结构。两者一起写，才能让后续 agent 同时尊重现状和方向。

## 验证

本次文档基于以下真实检查结果编写：

- `git -C /Users/dev/workspace2/agents_research/xagents status --short --branch`
  - 结果显示仓库当前为 `main`，且 `No commits yet`
- `ls -la /Users/dev/workspace2/agents_research/xagents`
  - 结果显示当前只有 `.git/` 和 `claude-code-tangtao.tar.gz`
- `tar -tzf /Users/dev/workspace2/agents_research/xagents/claude-code-tangtao.tar.gz | head -n 80`
  - 结果确认归档内存在 `claude-code3/` 及其源码目录结构
- `ls -la /Users/dev/workspace2/agents_research/claude-code-best`
  - 结果确认参考实现目录存在
- `ls -la /Users/dev/workspace2/agents_research/claw-code`
  - 结果确认参考实现目录存在
- `ls -la /Users/dev/workspace2/agents_research/claw/openclaw`
  - 结果确认主要参考实现目录存在，且仓内已有自己的 `AGENTS.md`

## 未覆盖项

这次没有做以下事情：

- 没有解压 `claude-code-tangtao.tar.gz`
- 没有深入分析 `claude-code3/` 的真实技术栈、构建命令和测试命令
- 没有新增 `notes/` 或 `extracted/` 目录
- 没有开始实现 `xagents` 自身的正式源码结构
- 没有创建实际 commit；这里只是先建立提交规则与教程模板基线
