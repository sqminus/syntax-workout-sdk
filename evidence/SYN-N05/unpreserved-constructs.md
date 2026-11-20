# SYN-N05 尚未保留的构造

原型在 `syntax-workout-markdown`（`publish = false`）。它不依赖 `syntax-workout-core`，也不把 `.workout.md` 转成 SDK 的 `Workout` / `Node`。转换还没有被证明无损，所以两条模型保持分开。

`MarkdownDocument::format` 返回当前原文。未编辑时与输入字节相同。`AddSet` 只在目标练习的最后一组后面插入一行规范写法。其余字节不动。文件末尾如果没有换行，插入前会先补一个换行，让新组单独成行。`StartWorkout`、`EditSet`、`DeleteSet`、`FinishWorkout` 同样只改目标行，或只插入新行。语义见 `evidence/SYN-N37/commands.md`。

含有下面任一「文件内」构造的文档是只读：编辑命令被拒绝，`format` 仍与原文相同。

## 文件内：保留原文，但不能编辑

| 构造 | 原因 |
| --- | --- |
| ` ```streams:* ` | 样本、时间戳、坐标行、自定义指标都没有建模。重写可能丢掉或多排样本。 |
| ` ```laps ` | 表格列、配速格、触发词拼写没有建模。 |
| 其他围栏，以及没有闭合的围栏 | 信息串和正文原样保留，不解释。 |
| 不能整行识别的组 | 递减组、休息暂停、次数区间、`@RIR`、`%` 强度、复选框、单独的 `52min` / `1h30m`、引号未闭合、行尾多余文字。这些行若按已知字段解析会丢掉剩下的字。 |
| 第一个练习标题之前的列表项 | 它不是一组。 |
| 第二个 `#` 标题 | 只有第一行 `#` 是训练标题。 |
| 其他无法归类的行 | 包括四级标题、HTML、链接、YAML front matter、围栏外的表格，以及空值的 `key:`。 |
| 混用换行风格 | 编辑时不能把无关行的换行归一。 |

`key: value`（值非空、出现在第一个练习之前）会原样保留键名，不转成 camelCase。`heart_rate` 和 `heart rate` 都保持原样。动作标题里的 `1.` / `1)` / `1 -` 编号留在原文里；视图里的名字会去掉编号，但 `format` 不改写标题。

## 不在本原型里建模的 SDK 概念

这些不是 `.workout.md` 里已经写出来、却被本原型丢掉的句子。它们是 SDK workout tree 有、而 Markdown 语法没有无损对应的东西。因此本原型完全不做转换。

- `Parallel`、`Circuit`、`Custom` 执行方式。现有 TypeScript bridge 在反向转换时会把它们压成顺序练习，并丢掉轮数。
- 组行没有覆盖的度量：作为度量的配速、心率样本、卡路里、爬升、自定义度量。
- SDK 强度里的 `PercentOfMax`、`RIR`、`Custom`。`@RPE` 和自重可以读写。
- 持久化的组 id / node id。语法里没有。`ExerciseRef` 是这一次解析里的练习下标，组下标是该练习里的下标。编辑命令不发明 id。

## 刻意不做的格式化

不注入 `source: syntax`，不注入 `*syntax*` 水印，不重排章节，不把已有组行改成规范写法。TypeScript `formatWorkout` 会做其中几件；那些改写会动到与本次编辑无关的文字，所以这里不用。

已有的 `---` 和单独一行的 `*syntax*` 会原样留下，也不因此变成只读。

## 已知的语义歧义

单独的 `30m` 按当前 TypeScript 解析器读成 30 米，不是 30 分钟。写入组行的命令因此拒绝写出读回去会变成距离的时长（例如 `60m`）。时长用 `60s` 或 `1:30` 这种时钟写法。

围栏、未识别组行和未知行的原文仍然在 `format` 结果里，只是不能对那个文件调用 `AddSet`。

## Fixture

`crates/markdown/tests/fixtures/syn-n05/` 里的四个文件是按公开语法写的合成样本，对应 `yuanjiadesu/syntax` 里 `packages/core/src/parser.ts` 的组行、streams 和 laps 例子。它们不是私人 vault，也不是整库迁移。测试只读这些文件，不回写。
