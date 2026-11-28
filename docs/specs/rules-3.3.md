# 3.3 规则与对照

`data/rules/3.3/` 保存按机制拆分的 JSON 规则包。每条效果或技能绑定 Nanoka 实体和文本字段。文本字段定位使用相对于中文详情的 JSON Pointer。带结构化倍率的技能还保存各段倍率记录的定位。

`data audit 3.3` 先离线验证快照，再核对源文件、实体、原文字节哈希、技能倍率、附带技能引用和注册的 `CustomRuleId`。输出给出规则数量、路径和待确认规则。发生来源漂移时，重新检查对应技能文本及数值，并更新受影响的规则和对照。

## 人工签收清单

```text
cargo run -p fairy-cli -- data review-sheet 3.3 --entity equipment --missing-only
cargo run -p fairy-cli -- data review-sheet 3.3 --entity weapon --id <entity_id> --format json
cargo run -p fairy-cli -- data review-sheet 3.3 --entity character --zzzhp <local_json_path>
```

`--entity` 支持 `equipment`、`weapon`、`character` 和 `bangboo`。默认输出 Markdown，也可用 `--format json`。命令离线验证快照和现有规则，列出中文原文、JSON Pointer、按原文 UTF-8 字节计算的 SHA-256、可用的结构化参数，以及已绑定规则的证据等级和忽略条款。空白且无规则绑定的文本字段略过。

`--missing-only` 保留未绑定规则或关联 `NeedsVerify`、`Provisional` 规则的字段及所属实体。总览和实体统计均在该筛选前计算，`--id` 将统计范围限定为指定实体。覆盖数反映规则的字段绑定情况，人工仍需逐条确认文本中的机制。

`--zzzhp` 仅在显式指定时读取本地 JSON。以中文名或 ID 匹配，单独显示增益摘要，标注「只读参考，禁止照搬结构」。对照内容不参与快照哈希、规则校验或覆盖统计。

## 代表快照

- 朱鸢、丽娜、妮可演示强化武装、跨人穿透、敌方减防、以太增伤与两套摇摆爵士四件套去重。规则覆盖丽娜和妮可核心技各档及防暴者Ⅵ型精炼各档。
- 仪玄演示贯穿力、音擎白值、云岿如我两件套与四件套满层联动。
- 简演示啮咬、强击异常暴击与影画。柳、薇薇安、维琳娜演示极性紊乱、异放、乱流与浸染。乱流通用表仍需实测，浸染增伤可传入已签收的数值。
- 克拉蕾演示初始暴伤转暴率、残痕、毁伤与影画倍率。蕾米埃尔演示多份虚曜、异化及注册的本人耀变路径。
- 真实伤害在解析对照中通过显式基础项验证。

## 输出

`calc` 输出组合总量、逐命中乘区、四阶段面板、各目标增益归因和待确认项。`--toggle-diff` 或 `--toggle-group` 对同一输入重新计算开关两端。相对伤害变化使用关闭时的期望伤害作分母，分母为零时输出空值。

耀变含多份虚曜时，`radiance_samples` 按输入顺序记录每份样本实际使用的面板及效果。样本关联 `segments` 中左闭右开的段索引。顶层记录招式本身的触发上下文。

`verify-golden` 读取 `data/golden/` 下的 JSON 用例数组，对照未取整期望伤害、期望显示伤害和可选的失衡或积蓄。用例附 `version`、`evidence`、`reference`、`input`、`expected`，并指定误差容限。`expected.noncritical_displayed_damage` 独立核对未暴击跳字，要求整数精确匹配。安比首段普攻的手填和装备两组样本记录同一笔 P0 跳字，期望伤害来自解析复算。

音擎白值与核心技乘算基数的 P0 样本位于 `data/golden/panel/`，由真实快照集成测试核对。面板精度容差见[公式规范](formulas-3.3.md#数值与结算单位)。
