# 0068 - 修复历史教程编号缺口

## 背景

在继续做仓库检修时，使用脚本检查 `tutorials/commit/` 的编号连续性，发现当前序列从 `0001` 到 `0160` 中缺少 `0068`。

周边教程显示：

- `0067-add-action-delegation-merge-directives.md` 讲的是 action delegation 的 merge directive
- `0069-add-provider-side-continuation-api.md` 讲的是 provider side continuation API

也就是说，`0068` 是一个历史缺口，而不是这轮新功能缺少教程。为了不改写 git 历史，也不伪造旧提交的具体 diff，这里补一篇透明的“编号修复说明”。

## 为什么不重命名后续教程

后续教程编号已经被大量提交、README 和协作习惯引用。把 `0069` 之后的文件整体重编号，会制造更大的历史漂移：

- 旧提交说明里的教程路径会失效
- 后续协作者看到的编号和 git 历史对不上
- 大量无业务意义的 rename 会污染 blame

因此更稳的修复方式是：补上缺号文件，并明确说明它是历史编号修复。

## 入门补充：教程编号也是协作接口

`tutorials/commit/NNNN-*.md` 不只是文档排序，它也是人和 agent 之间的协作接口。编号连续有几个实际价值：

- 后续 agent 可以快速找到“下一个编号”
- code review 时可以确认提交是否漏教程
- 新人可以按时间顺序阅读实现演进

所以这类缺号即使不影响编译，也值得在检修阶段补齐。

## 验证

可以用下面的命令检查是否仍有缺号：

```bash
python3 - <<'PY'
from pathlib import Path
files = sorted(Path("tutorials/commit").glob("*.md"))
nums = [int(p.name.split("-", 1)[0]) for p in files if p.name[:4].isdigit()]
missing = [n for n in range(nums[0], nums[-1] + 1) if n not in nums]
print(f"first={nums[0]:04d} last={nums[-1]:04d} missing={missing or 'none'}")
PY
```

本次修复后应显示 `missing=none`。
