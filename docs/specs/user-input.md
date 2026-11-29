# 静态计算输入

队伍由 1 至 3 名代理人和可选的邦布组成。槽位是稳定身份，用于招式归属、队伍条件和效果追踪。每名代理人记录等级、突破、核心技、影画、潜能和各组技能等级。可选音擎配置保存等级、突破与精炼。

## 配装

- `PanelInput` 接收已经形成的局外面板和装备套装件数，适用于手录和一图流导入。套装选择用于展开技能类或条件类效果。面板包含局外套装属性、音擎高级属性与角色局外效果。音擎天赋由引擎在局内阶段统一加算。
- `DiscBuildInput` 输入 1 至 6 号位各自的驱动盘件，可留空。每件保留套装、品质、强化等级、主属性和具体副词条，适用于扫描导入和换装。计算先从养成、音擎及盘件构建局外面板，再接入局内增益。

两条路径汇合到同一个局外面板。手填 JSON 的 `stats` 支持以 `pre_combat_attack` 等属性名为键的对象，也可接收 `StatSheet` 定长数组。缺少的键按零处理。比例用小数，贯穿类手填面板要给出已包含固有转换的贯穿力，锋御类手填面板要给出局外锐爆伤害 `pre_combat_sharp_crit_damage`（如克拉蕾填 1.5）。装备模式从角色目录带入基础锐爆伤害。代理人、音擎和邦布的局外成长仍用于可读取基础白值的规则。

代理人突破填 0 至 5，对应目录中从 1 开始的突破记录。核心技填 0 至 6，0 表示初始核心技文本。技能组等级使用目录组名，例如 `chain` 或 `special`。

## 外部 JSON 导入

```sh
cargo run -p fairy-cli -- import --input <FILE> [--format auto|enka|drive-discs] [--version 3.3] [--bundle <BUNDLE>] [--inventory-output <FILE>] [--agents-output <FILE>]
```

默认 `auto` 识别展柜或背包。可用 `--bundle` 离线导入，也可通过全局参数 `--cache-root` 指定 Nanoka 快照目录。省略两个输出参数时，stdout 返回包含 `agents`、`inventory` 和 `warnings` 的 JSON。指定文件输出时，每个文件保存对应数组，提示写入 stderr，已有文件会保留。

- `enka` 接受 `PlayerInfo.ShowcaseDetail.AvatarList`，保留展柜中的角色养成和装备。驱动盘由原始套装及属性 ID 识别，百分比词条使用原始万分值，副词条按基础值和档数计算。无法识别的角色、音擎或驱动盘会跳过相应条目并报告提示。[Enka.Network ZZZ API](https://github.com/EnkaNetwork/API-docs/blob/master/docs/zzz/api.md)
- `drive-discs` 接受 Fairy 原生 `InventoryDisc[]`、`zzz_calculator` v1 个人备份或驱动盘导出，以及数组、`{ "discs": [...] }`、`{ "driveDiscs": [...] }` 形式的通用备份。个人备份读取当前账号的驱动盘。驱动盘可用游戏套装 ID 或 3.3 中文套装名。非法盘件会报告行号和原因并终止导入。

通用行使用 `id`（可选）、`setId` 或 `setName`、`slot`、`rarity`、`level`、`mainStat`、`subStats`。槽位为 1 至 6，品级为 B、A、S 或对应的 2、3、4。词条可用 `{ "stat": "Crit Rate", "value": "24%" }` 或 `{ "暴击率": "24%" }`。普通数字采用 Fairy 的单位，`0.24` 表示 24%，`mode: "pct"` 时数字 `24` 表示 24%。生命、攻击和防御的百分比词条可用 `HP%` 等词条名、带百分号的数值或显式 `mode: "pct"` 区分。

`inventory` 使用[配装求解的背包格式](analysis-and-optimizer.md#背包配装求解)。`agents` 每项含 `name` 和 `build`，把 `build` 放入 `calc` 或 `analyze` 输入的 `team.first`、`team.second` 或 `team.third`，再指定敌人与招式。WASM 可调用 `FairyEngine.import_json(payload_json, format)`，返回同样的结果 JSON。

## 敌人和场地

敌人可选择预设并覆写各字段，也可提供完整自定义值。图鉴预设使用 `图鉴ID` 或 `图鉴ID:变体ID`，并指定等级。关卡敌人使用 `场地ID#阶段ID#房间ID#变体ID`，例如阶段在场地目录中使用的完整 ID。关卡同等级数值优先于图鉴基础曲线。场地可选期数预设、阶段和增益覆写，也可提供自定义场地与增益。

`BuffControlOverride` 支持分组和条目启用、叠层、参数及手动追加 Buff。未知条目、无效层数及不在队伍中的槽位应在输入解析时反馈。

## 招式组合

每条组合记录指定技能、非零次数、该条是否处于失衡、延迟和附带伤害是否计入。`HitAttribution` 分别保存招式持有者、异常强度提供者、异常类触发者。依规则要求的槽位必须存在，异常强度也可由后续计算阶段的有效积蓄生成虚拟提供者。

命中的 `context.target_hp_ratio` 可指定目标当前生命值占最大生命值的比例，范围为 0 至 1。省略时，依赖目标血量的条目条件不成立。

组合只评估用户指定的状态与次数。招式引起的延迟或附带事件拥有独立结算类型和继承规则，最终与父招式合计。已录入的技能可按 ID 使用，其他技能由 `custom_skills` 提供段数据并标记待核对。用 `context` 填写异常剩余秒数、阈值、有效积蓄贡献与虚曜样本。邦布贡献使用空槽位，需在队伍中选择实际邦布。缺少乱流倍率表时，调用者须提供基础倍率、补偿周期和每周期倍率。
