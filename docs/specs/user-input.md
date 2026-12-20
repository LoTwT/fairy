# 静态计算输入

队伍由 1 至 3 名代理人和可选的邦布组成。槽位是稳定身份，用于招式归属、队伍条件和效果追踪。每名代理人记录等级、突破、核心技、影画、潜能和各组技能等级。可选音擎配置保存等级、突破与精炼。

## 配装

- `PanelInput` 接收已经形成的局外面板和装备套装件数，适用于手录和一图流导入。套装选择用于展开技能类或条件类效果。面板包含局外套装属性、音擎高级属性与角色局外效果。音擎天赋由引擎在局内阶段统一加算。
- `DiscBuildInput` 输入 1 至 6 号位各自的驱动盘件，可留空。每件保留套装、品质、强化等级、主属性和具体副词条，适用于扫描导入和换装。计算先从养成、音擎及盘件构建局外面板，再接入局内增益。

两条路径汇合到同一个局外面板。手填 JSON 的 `stats` 支持以 `pre_combat_attack` 等属性名为键的对象，也可接收 `StatSheet` 定长数组。缺少的键按零处理。比例用小数，贯穿类手填面板要给出已包含固有转换的贯穿力，锋御类手填面板要给出局外锐爆伤害 `pre_combat_sharp_crit_damage`（如克拉蕾填 1.5）。装备模式从角色目录带入基础锐爆伤害。代理人、音擎和邦布的局外成长仍用于可读取基础白值的规则。

代理人突破填 0 至 5，对应目录中从 1 开始的突破记录。核心技填 0 至 6，0 表示初始核心技文本。技能组等级使用目录组名，例如 `chain` 或 `special`。

## 外部 JSON 导入

```sh
cargo run -p fairy-cli -- import --input <FILE> [--format auto|enka|drive-discs|screenshot-draft|youkai] [--version 3.3] [--bundle <BUNDLE>] [--inventory-output <FILE>] [--agents-output <FILE>]
```

默认 `auto` 依次识别展柜、`youkai.scan` 扫描导出、截图草稿或驱动盘背包。可用 `--bundle` 离线导入，也可通过全局参数 `--cache-root` 指定 Nanoka 快照目录（导入 `screenshot-draft` 且未用 `--bundle` 时同步加载 `--rules-root` 以执行局外面板对账）。省略两个输出参数时，stdout 返回包含 `agents`、`inventory`、`warnings`（截图草稿模式下含 `reports`，`youkai` 模式下含 `inventory_source`）的 JSON。指定文件输出时，每个文件保存对应数组，提示写入 stderr，已有文件会保留。

- `enka` 接受 `PlayerInfo.ShowcaseDetail.AvatarList`，保留展柜中的角色养成和装备。驱动盘由原始套装及属性 ID 识别，百分比词条使用原始万分值，副词条按基础值和档数计算；账号 UID 在生成盘 ID 前执行确定性不可逆 SHA-256 短哈希（`enka:acct-<12位十六进制>:<equip_uid>`），全链路不落盘明文 UID。无法识别的角色、音擎或驱动盘会跳过相应条目并报告提示。[Enka.Network ZZZ API](https://github.com/EnkaNetwork/API-docs/blob/master/docs/zzz/api.md)
- `drive-discs` 接受 Fairy 原生 `InventoryDisc[]`、`zzz_calculator` v1 个人备份或驱动盘导出，以及数组、`{ "discs": [...] }`、`{ "driveDiscs": [...] }` 形式的通用备份。个人备份读取当前账号的驱动盘。驱动盘可用游戏套装 ID 或 3.3 中文套装名。非法盘件会报告行号和原因并终止导入。
- `screenshot-draft` 接受从米游社战绩卡片等截图提取的单份对象、数组或 `{ "format": "fairy-screenshot-draft", "drafts": [...] }`。支持 3.3 中文代理人/音擎/套装名、米游社核心技编号（`"01"` 至 `"07"` 或 `"A"` 至 `"F"`，对应内部 `core_level` `0..=6`）、带 `%` 数值字符串区分同名百分比/固定词条、副词条可选 `upgrade_count`（`+1`/`+2`/`+3` 强化徽章）以及可选的顶部局外面板 `panel`（支持 `{ "total", "base", "bonus" }` 拆分）。
  - **隐私脱敏**：草稿格式不定义也不保留 `uid`、`nickname` 等账号字段；若输入误带此类键，导入器会自动忽略并给出提示。
  - **行级校验与面板交叉对账**：有驱动盘时逐行核对 S 级 15 级主词条与副词条档位步长/`+N` 徽章一致性；若同时提供 `panel` 并加载了规则引擎，会用 `Engine::evaluate_pre_combat_panel` 计算局外面板（含 2 件套与局外转模）做分属性容差对账，并在边界等级（10/20/30/40/50 级）自动反推唯一匹配的突破档位。生命/攻击/防御保留倍率自适应容差以兼容外部数据精度差（仍远小于单档副词条步长），暴击/暴伤/穿透率/属伤等采用严格容差，失配时输出 `reports[].panel_checks` 与单档/2 件套排查提示。
  - **不可观测项与面板降级**：音擎精炼星标不影响局外面板、潜能不展示在卡片上，均在 `reports[].review_items` 与 `warnings` 显式提醒人工确认。若截图仅含面板而无驱动盘（`discs` 为空），会降级输出 `AgentBuild::Panel`（带可选 `equipped_set_counts`），可直接用于 `calc` 与 `analyze`。多模态读图流程见 [skills/miyoushe-screenshot/SKILL.md](../../skills/miyoushe-screenshot/SKILL.md)。
- `youkai` 接受 `youkai` 公共扫描导出 JSON v2（`format: "youkai.scan"`、`formatVersion: 2`、`session.game: "zzz"`、`session.entity: "driveDisc"`），输出驱动盘背包与结构化来源元数据 `inventory_source`（含 `kind`、`session_id`、`saved_revision`、`scope_slots`、`coverage_status`、`slot_sources_slots`、`captured_count`、`excluded_count`、`skipped_count`、`unresolved_equipped_count`）。
  - **分层错误处理**：外壳字段不合法、计数对账失败（`capturedCount != items.len() + excludedCount`）、`scope.slots` 为空/重复/越界（`1..=6`）或任意条目 `sequence <= 0` / 重复时整文件返回错误；允许 `items: []` 空数组并保留完整 `inventory_source` 与提示。单件校验失败（未知 `setId`、非 `S` 品级、非法 `managementState`、`state == "unequipped"` 但 `agentId` 非空、词条不合法或未通过 `validate_disc`）仅跳过该件并在 `warnings` 中附带 `sequence` 与套装/号位信息。
  - **盘件语义与校验**：盘 ID 固定为 `youkai:{session.id}:{item.sequence}`（存在 `origin` 时亦不改用 `origin`）；套装按数值 `data.setId` 关联目录（与文件 `catalog.sets` 名称交叉比对时先 `.trim()`）；`managementState` 三态映射为 `locked` / `discarded` / 均否；`equipped` 中未知 `agentId` 保留盘件、置 `equipped_by: null` 并带 `sequence` 告警，`equipped == null` 或 `state == "equipped" && agentId == null` 按未解析装备者汇总计数并写入 `warnings`。百分比十进制字符串在字符串层小数点左移两位后单次解析为 `f64`，与 `enka` 对应 S 级百分比词条保持逐 bit 一致；同时复用 S 级 15 级主词条与副词条步长/`enhancementRolls`（`0..=5`）交叉检查，对 OCR 漏小数点等异常给出带 `sequence` 的非阻断告警。

通用行使用 `id`（可选）、`setId` 或 `setName`、`slot`、`rarity`、`level`、`mainStat`、`subStats`。槽位为 1 至 6，品级为 B、A、S 或对应的 2、3、4。词条可用 `{ "stat": "Crit Rate", "value": "24%" }` 或 `{ "暴击率": "24%" }`。普通数字采用 Fairy 的单位，`0.24` 表示 24%，`mode: "pct"` 时数字 `24` 表示 24%。生命、攻击和防御的百分比词条可用 `HP%` 等词条名、带百分号的数值或显式 `mode: "pct"` 区分。

`inventory` 使用[配装求解的背包格式](analysis-and-optimizer.md#背包配装求解)。`agents` 每项含 `name` 和 `build`，可手动放入 `team.first` / `second` / `third`，也可直接通过 `fairy-cli preset` 或 `calc --agent` / `analyze --agent` 按 3.3 排轴与敌人预设一键组装 `CalculationInput`：

```sh
cargo run -p fairy-cli -- preset --list 蕾米埃尔 --bundle data/raw/bundle-3.3.json
cargo run -p fairy-cli -- preset --list-fields 690501 --bundle data/raw/bundle-3.3.json
cargo run -p fairy-cli -- preset --agent agents.json --rotation auto --team auto --field 690501 --field-stage 库萨里库 --field-buff 极魄 --bundle data/raw/bundle-3.3.json -o calc-input.json
cargo run -p fairy-cli -- analyze --agent agents.json --team auto --field 690501 --field-stage 库萨里库 --field-buff 极魄 --bundle data/raw/bundle-3.3.json --output-format markdown
```

- `--agent` 兼容 `import` 完整输出（`ImportResult`）、`--agents-output` 数组、单个 `ImportedAgent` 或 `AgentBuildInput`；多名代理人时可用 `--agent-name` 或 `--agent-index` 选择。
- `--rotation` 默认 `auto`：包含 15 套专属爆发/异常轴——直伤/贯穿/锐化（零号·安比、叶瞬光、仪玄、星见雅、伊芙琳、朱鸢、克拉蕾）以及异常/耀变/乱流/异放/极性紊乱（蕾米埃尔、菲欧妮、维琳娜、薇薇安、月城柳、简、爱丽丝、爱芮）；其余代理人自动按目录选取最高倍率招式构成 `standard` 循环。流明单人按 P0 实测回落 0% 中立抗性。
- `--team` 可选（省略则按单人计算）：填入 `auto` 或专属 3 人配队预设 ID（如 `remiel-lumen-anomaly`、`fioni-velina-turbulence`、`velina-fioni-turbulence`、`vivian-yanagi-abloom`、`yanagi-vivian-disorder`、`jane-burnice-assault`、`silver-anby-aftershock`、`yixuan-sheer-team`、`miyabi-frost-team`、`yeshunguang-verdict-team`）。CLI 优先复用导入文件中已存在的对应队友配装，缺失槽位自动补齐 60 级核心 F 的标准化基线队友模板，并按角色已解锁条件启用核心配队增益组（含耀变双虚曜样本、薇薇安动态元素异放含风属性 `20013315`、维琳娜双 P1 基准乱流段）。未设专属配队的代理人用 `--team auto` 自动搭配通用双支援队。
- `--field` / `--field-stage` / `--field-buff`（可多次传入）：一键挂载危局强袭战或式舆防卫战场地预设、指定房间/首领阶段与三选一或状态增益（支持短 ID 如 `690511` / `69015101` 或中文名）。指定 `--field` 且省略 `--enemy` 时自动联动该阶段主首领（实际等级、血量、防御与抗性）；用 `preset --list-fields [筛选词]` 可查看当前版本已绑定结构化规则的场地、首领与增益（3.4 共 18 期）。
- `--enemy` 默认在未指定 `--field` 时取 `boss-70`（70 级标准首领，防御 952.8、0% 抗性、失衡 150%），可选 `boss-70-weak`（-20% 抗性）、`boss-70-resist`（+20% 抗性）、`stage` 或任意目录敌人 ID。
- `calc`、`analyze`、`optimize`、`import` 均支持 `--output-format json|markdown`（默认 `json` 保持脚本兼容；`markdown` 输出中文摘要表）。WASM 对应提供 `FairyEngine.import_json`、`FairyEngine.build_preset_input`、`FairyEngine.list_agent_presets` 与 `FairyEngine.list_field_presets`。

## 敌人和场地

敌人可选择预设并覆写各字段，也可提供完整自定义值。图鉴预设使用 `图鉴ID` 或 `图鉴ID:变体ID`，并指定等级。关卡敌人使用 `场地ID#阶段ID#房间ID#变体ID`，例如阶段在场地目录中使用的完整 ID。关卡同等级数值优先于图鉴基础曲线。场地可选期数预设、阶段和增益覆写，也可提供自定义场地与增益。

`BuffControlOverride` 支持分组和条目启用、叠层、参数及手动追加 Buff。未知条目、无效层数及不在队伍中的槽位应在输入解析时反馈。

## 招式组合

每条组合记录指定技能、非零次数、该条是否处于失衡、延迟和附带伤害是否计入。`HitAttribution` 分别保存招式持有者、异常强度提供者、异常类触发者。依规则要求的槽位必须存在，异常强度也可由后续计算阶段的有效积蓄生成虚拟提供者。

命中的 `context.target_hp_ratio` 可指定目标当前生命值占最大生命值的比例，范围为 0 至 1。省略时，依赖目标血量的条目条件不成立。

组合只评估用户指定的状态与次数。招式引起的延迟或附带事件拥有独立结算类型和继承规则，最终与父招式合计。已录入的技能可按 ID 使用，其他技能由 `custom_skills` 提供段数据并标记待核对。用 `context` 填写异常剩余秒数、阈值、有效积蓄贡献、虚曜样本或可选的 `turbulence_coefficients` 覆写（6 种非风非流明元素未显式提供时采用双 P1 默认乱流表）。邦布贡献使用空槽位，需在队伍中选择实际邦布。
