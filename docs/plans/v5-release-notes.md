# v5（0.5.0）发布说明

- 状态：已发布。2026-10-31 推送 tag `v0.5.0`（指向 main `734e5d8d`），
  [Release 工作流 run 41155448675](https://github.com/LoTwT/fairy/actions/runs/41155448675) 通过 OIDC 发布两个包并创建
  [GitHub Release v0.5.0](https://github.com/LoTwT/fairy/releases/tag/v0.5.0)。
- 日期：2026-10-25 起草；2026-10-31 按发布提交更新。
- 基线：`origin/main @ 734e5d8d`（#337）；草稿原基线 `6a138847`（#321）之后又并入 #322—#337。
- 范围：0.5.0 的公开契约变更、制品事实、验证证据、已知限制与发布检查结果。

> 发布后核对：npm `@randomplay/core@0.5.0` 与 `@randomplay/data@0.5.0` 均已存在，两个包的 `latest` 均为 `0.5.0`；
> GitHub Release `v0.5.0` 非草稿、非预发布。

## 1. 版本与契约

| 项                                                                 | 值                                                                        | 说明                              |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------- | --------------------------------- |
| 根包 `fairy`                                                       | `0.5.0`                                                                   | 私有仓库包                        |
| `@randomplay/core`                                                 | `0.5.0`                                                                   | 已发布                            |
| `@randomplay/data`                                                 | `0.5.0`                                                                   | 已发布                            |
| `@randomplay/shared`                                               | `0.0.0`                                                                   | `private: true`，不发布           |
| `CALCULATION_CONTRACT_VERSION`                                     | `3`                                                                       | 目录变体机制判别联合              |
| `StaticEffectCatalog.schemaVersion`（`static-catalog.json`）       | `2`                                                                       | 旧字段形状不再接受                |
| effects `revision`（`static.json` / catalog / coverage）           | `60`                                                                      | 三制品同次生成                    |
| `static.json.schemaVersion` / `static-coverage.json.schemaVersion` | `1` / `1`                                                                 | 形状未变                          |
| 技能 `rulesVersion` / 属性 `rulesVersion`                          | `agent-actions/5` / `panel-attributes/2`                                  | 两份内部 manifest                 |
| `snapshotId`                                                       | `sha256:8663cbf01382c31f854fc38a2b552ed45fba0c11020c11fff465b5399e9b5349` | 由已发布 tarball 运行完整示例读取 |
| `gameVersion`                                                      | `3.3`                                                                     | 计算数据版本                      |
| ZZZ-HP 来源提交                                                    | `991bb0ef2a00387f8a1fa18293bbda17256d7270`                                | 静态效果与技能证据                |

版本号来源：[根 `package.json`](../../package.json)、[core `package.json`](../../packages/core/package.json)、
[data `package.json`](../../packages/data/package.json) 与 [shared `package.json`](../../packages/shared/package.json)。
契约常量来源：[`packages/shared/src/calculation.ts`](../../packages/shared/src/calculation.ts)。

## 2. 破坏性变更

1. `StaticCatalogVariant` 的 9 个并列 optional 机制字段被移除，改为单一可选
   `mechanism: StaticCatalogVariantMechanism`。新类型是判别联合，每个 arm 只接受自己的字段。
2. 旧字段不再读取，也不存在双形状兼容窗口。`static-catalog.json` 中变体顶层的旧 9 字段出现次数为 0；
   `independent-settlement` 的 `damageItemRequirements` 等 arm 内部字段名仍沿用。
3. `CALCULATION_CONTRACT_VERSION` 由 `2` 升至 `3`；不支持的契约版本会被 core 拒绝。
4. `static-catalog.json` 的 `schemaVersion` 由 `1` 升至 `2`，core 校验目录 `schemaVersion`；data-product 读取器分别断言 rules=1、catalog=2、coverage=1。
5. 消费方必须与同版 core/data 一起使用。混用 0.5.0 与 0.4.x 的 data/core 会因契约或制品版本不一致而失败。
6. `AgentActionCalculation` 与 `ResolvedAgentAction` 新增 `anomaly-settlement` 分支（#337）。对动作计算种类做穷尽
   `switch` 的消费方需要处理该分支；结果不并入直伤合计。

正式形状、命名理由与不变量见 [P4-2 计划第 2 节](phase4-catalog-mechanism-union.md#2-正式形状)。

### 草稿之后并入的公开新增

以下为 #322—#337 带来的新增字段或类型，契约版本保持 `3`：

- 效果条件新增 `otherTeammateAgentEntityIds`（与 `otherTeammateProfessions` 取 OR，#334）。
- 属性来源新增 `holder-anomaly-source`，要求异常来源与属性来源都是绑定 holder 的同一实体（#336）。
- 动作新增可选 `minimumMindscapeRank`；data 根入口新增导出 `ResolvedActionDamageItem` 与
  `ResolvedActionMultiplierInput`，解析后的伤害项可携带 `multiplyByInput`（#337）。
- core 在穿透之前先钳制防御调整（#332），会改变相应边界输入的计算结果。

## 3. 迁移映射

旧字段到新 `mechanism` arm 的机械映射如下。完整 arm 形状、组合规则与代表变体见
[P4-2 计划第 3 节](phase4-catalog-mechanism-union.md#3-迁移映射)，本页不重复规范正文。

| 旧字段                              | 新位置                                                     | 规则                         |
| ----------------------------------- | ---------------------------------------------------------- | ---------------------------- |
| `damageItemRequirements`            | `independent-settlement.damageItemRequirements`            | 原数组原序复制；非空         |
| `exclusiveDamageItem: true`         | `independent-settlement.isolateDamageItems: true`          | 仅该 arm；要求恰好一个要求项 |
| `layerCountInputName`（无伤害项）   | `complete-state.layerCountInputName`                       | 1:1                          |
| `layerCountInputName`（有伤害项）   | `independent-settlement.completeState.layerCountInputName` | 嵌套                         |
| `holderLevelInputName`              | `holder-level.holderLevelInputName`                        | 1:1                          |
| `windsweptDirectDamage`             | `windswept-direct.metadata`                                | 1:1                          |
| `elementBuffInputs`                 | `element-buff-inputs.inputs`                               | 1:1，非空                    |
| `declaredTeammateBeneficiary: true` | `declared-teammate-beneficiary`                            | 去掉布尔值                   |
| `squadUniqueEffect: true`           | `squad-unique`                                             | 去掉布尔值                   |
| `parameterMapping`                  | `luminize-proficiency-mapping.mapping`                     | 1:1                          |

## 4. 影响范围

- **公开类型**：[`StaticCatalogVariant`](../../packages/shared/src/effects.ts) 只保留一个可选 `mechanism`；
  匿名对象提取为 `StaticCatalogWindsweptDirectDamage`、`StaticCatalogElementBuffInput` 与
  `StaticCatalogParameterMapping`。技能类型的新增见第 2 节。
- **数据制品**：`static-catalog.json` 变为 `schemaVersion: 2`，37 个变体携带 `mechanism`；
  `static.json` 与 `static-coverage.json` 形状不变。技能目录新增菲欧妮 4 个独立异放动作（`agent-actions/5`）。
- **`@randomplay/core`**：类型、目录解析/校验与运行时执行改为按 `mechanism.kind` 分派；错误指针落到
  具体 arm 字段。旧字段输入被拒绝。
- **`@randomplay/data`**：`./definitions/effects/static-catalog.json` 子路径的消费方按新形状读取；
  authoring 编译器只接受 `mechanism`。
- **不受影响**：规则层 `activation` / `triggered` / `continuous` / `instant` / `modification`、
  目录根部 `mechanisms` envelope、`variant.target` / `status` / `reason` / `explanation`、
  `integrated` 归档、属性制品与 `publication.json` 的形状。

## 5. 数据事实

以下计数直接读取发布提交 `734e5d8d` 的制品。

| 项                | 值                                                                                  | 来源                                                                                   |
| ----------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| 规则              | 948 条（944 条 `contribution`、4 条 `modification`）                                | [`static.json`](../../packages/data/definitions/effects/static.json)                   |
| 目录变体          | 1,489 个                                                                            | [`static-catalog.json`](../../packages/data/definitions/effects/static-catalog.json)   |
| 机制变体          | 37 个                                                                               | 同上                                                                                   |
| 机制 arm 分布     | 29 个 `independent-settlement`、2 个 `element-buff-inputs`，其余 6 个 arm 各 1 个   | 同上                                                                                   |
| 补充记录          | 108 条（74 条 integrated、34 条 out-of-scope）；authoring 覆盖其中 68 条 integrated | [`static-coverage.json`](../../packages/data/definitions/effects/static-coverage.json) |
| 目录实体 / 选择项 | 196 / 1,008                                                                         | `static-catalog.json`                                                                  |
| 技能动作          | 62 名代理人、1,352 条动作（1,166 伤害、174 仅失衡、4 光耀、4 独立异放、4 不可用）   | [`skills/manifest.json`](../../packages/data/definitions/skills/manifest.json)         |

`independent-settlement` 中 14 个变体启用 `isolateDamageItems`，2 个南宫羽变体启用 `completeState`。
草稿之后新增的 6 条 integrated 补充记录按[转换器与作者层边界决策](converter-authoring-boundary-decision.md)
只由 converter 维护，不进入 authoring。

## 6. 验证证据

发布前在 main `734e5d8d` 上执行（2026-10-31）：

| 入口                                                                                          | 结果                                                                                |
| --------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| `generate:static-effects`（ZZZ-HP `991bb0e` 固定源码，新候选目录）                            | 三制品与已提交版本逐字节一致                                                        |
| `pnpm check`                                                                                  | 通过；core 5,733 passed + 11 skipped，data 4,913 passed，两包 `verify:pack` 通过    |
| `pnpm --filter @randomplay/data verify:browser`                                               | 通过（1 test）                                                                      |
| 工作区外只安装两个 tarball 并运行[完整示例](../specs/core/static-calculation.md#完整计算示例) | 期望 11555.135260、显示 6256 / 15687，与参考值一致；两种面板输入结果相同            |
| `authoring:verify`                                                                            | 99 records、89 options、68 supplements、0 differences、三制品字节一致               |
| CI                                                                                            | #322—#337 各 6/6 项检查通过                                                         |
| Release 工作流                                                                                | run 41155448675 通过；完整检查、浏览器验收、安装复核、逐包发布与 Release 创建均成功 |

发布制品摘要（npm registry 与工作流日志一致）：

| 包                       | integrity                                                                                         |
| ------------------------ | ------------------------------------------------------------------------------------------------- |
| `@randomplay/core@0.5.0` | `sha512-qt0+FW8amHThwLAuDcKJ2u9kQkF8c3Vb7SSmPzXSTkZCf5L4M1alkxi1KGZt3L3H2omahFLSb94PwcpfNaPHtQ==` |
| `@randomplay/data@0.5.0` | `sha512-XVqg7+kLRe3gUccn9BZkCkHDr9fFMjZnXRUUC+WMyT08l8Nr4cOzKe0WsTu+R2uZBnqzx/0pNtjgNlJdVOUiPw==` |

相关 PR：

| PR   | 内容                                                    | 合并提交   |
| ---- | ------------------------------------------------------- | ---------- |
| #301 | P2-4b-lite 首条真实补充记录迁移                         | `0d94fadd` |
| #303 | P4-2 目录变体机制判别联合                               | `1b111b58` |
| #304 | P4-2 hardening：基线 arm 校验、逐制品版本、叶子错误指针 | `ee85d2e6` |
| #305 | CI 显式校验 authoring 等价性与制品依赖图                | `4822a054` |
| #306 | PR04 重型用例拆分，稳定 core 测试                       | `a74f340f` |
| #309 | 机制诊断、authoring guard 与文档收口                    | `36a8e799` |
| #310 | P4-1 authoring 机制覆盖                                 | `29ab5777` |
| #311 | P2-4c 补充记录批量迁移                                  | `6c2177b3` |
| #312 | P2-4d 音擎补充选项批量作者化                            | `6163ac8d` |
| #313 | P2-4e 单变体代理人/驱动盘补充选项                       | `b20de333` |
| #314 | P2-4f 多 variant 补充选项                               | `a9eeeaa4` |
| #315 | P2-4g 洛克茜补充选项                                    | `015833b1` |
| #316 | P2-4h 洛克茜初始回能转化                                | `8d6935a5` |
| #317 | P2-4i 最后 4 条专用结算补充选项                         | `828ce5a9` |
| #318 | 补充记录迁移文档收尾                                    | `f7cc871f` |
| #319 | authoring 分组不变量与打包 store 绑定                   | `4f69e508` |
| #320 | converter / authoring 边界决策                          | `b5cf0462` |
| #321 | stun 参数范围与 P2 收口                                 | `6a138847` |
| #322 | 发布证据与链接对齐                                      | `ac495811` |
| #323 | 静态效果来源升级到 ZZZ-HP 991bb0e                       | `023555aa` |
| #324 | 维琳娜异常增伤不再重复计入                              | `4b6063b6` |
| #325 | 收窄宽口径异常增伤范围                                  | `b65cddb6` |
| #326 | 怒目金刚精炼 2 恢复贯穿伤害                             | `37783e35` |
| #327 | 技能证据切换到 ZZZ-HP 991bb0e                           | `2aea7010` |
| #328 | D6 动作来源身份回填                                     | `d35f626f` |
| #329 | converter 语义改为处理器表分派                          | `a2015864` |
| #330 | revision 53—56 范围回归                                 | `df3ceb29` |
| #331 | ZZZ-HP 991bb0e 公式用例迁移                             | `056e477d` |
| #332 | 穿透前钳制防御调整                                      | `075822e2` |
| #333 | 洛克茜 M6 与 Claret Maim 静态 e2e 用例                  | `abd395d8` |
| #334 | 菲欧妮额外能力暴伤同队资格                              | `0d295779` |
| #335 | 菲欧妮 M4 六元素独立异放                                | `b17a1f8a` |
| #336 | 菲欧妮 M2 灼烧持续时间按施加者门控                      | `3bd08931` |
| #337 | 菲欧妮 CAL 与 M4 独立异放动作                           | `734e5d8d` |

数据管理状态的维护流程见[来源数据整合规范](../specs/data/integration.md#数据管理状态的同步维护)。
发布过程未修改 `integrated`、definitions、`dist` 或管理记录。

## 7. 已知限制

- authoring 覆盖 99/948 条规则、89/1,008 个选项与 68/74 条 integrated 补充记录；其余由 converter 产生。
  authoring 是这些条目的独立断言层，不是主数据来源；边界与重新评估条件见
  [转换器与作者层边界决策](converter-authoring-boundary-decision.md)。
- authoring 分组标签与补充记录 `effectIds` 已由结构不变量约束，见
  [P2 分组不变量记录](phase2-authoring-group-invariants.md)。
- CI 只验证 authoring 与已提交制品一致，不重新运行 converter；转换器当前输出的一致性需要
  持有固定 raw 重新生成核对（本次发布已核对，见第 6 节）。
- 34 条 out-of-scope 补充记录带 `reason`，作者层不表达该字段，继续由 converter 生成。
- 独立异放不自动触发或模拟异常状态、积蓄、持续时间或战斗时间线，由调用方显式声明。
- P4-3（目录根部 `mechanisms` envelope）后置。
- 规则层 `activation` / `triggered` / `continuous` / `instant` / `modification` 收敛（P4-5）不做；Phase 3 公共 manifest 外壳继续暂缓。

其余限制沿用
[P4-2 计划第 4 节](phase4-catalog-mechanism-union.md#4-生成与作者层)、
[第 9 节](phase4-catalog-mechanism-union.md#9-后置事项)与 [P2-4b-lite 记录](phase2-miyabi-supplement-migration.md)。

## 8. 发布检查清单

按[包边界与联动发布](../specs/packages.md#发布操作)执行；用户于 2026-10-31 确认目标版本 `0.5.0` 并授权发布。

| 步骤                                                      | 状态                                                  |
| --------------------------------------------------------- | ----------------------------------------------------- |
| 确认 `main` 工作区干净，且待发布提交已进入 `main`         | 已完成：`734e5d8d`，与 origin 同步                    |
| 持有固定 raw 时重新生成三制品并核对字节                   | 已完成：逐字节一致                                    |
| 确认根包 / core / data 的 `0.5.0` 版本与发布授权          | 已完成                                                |
| 打 `v0.5.0` tag 并推送到已核实的目标仓库                  | 已完成：`LoTwT/fairy`，tag 指向 `734e5d8d`            |
| 发布 `@randomplay/core@0.5.0` 与 `@randomplay/data@0.5.0` | 已完成：run 41155448675                               |
| 核对 npm `latest`、dist-tags、tarball 清单与 integrity    | 已完成：两包 `latest` 为 `0.5.0`，integrity 见第 6 节 |
| 创建或核对 GitHub Release `v0.5.0`                        | 已完成：非草稿、非预发布                              |

## 9. 相关文档

- [转换器与作者层边界决策](converter-authoring-boundary-decision.md)：converter 作为唯一语义事实来源、authoring 冻结为断言层及重新评估条件。
- [P4-1 authoring 机制覆盖](phase4-authoring-mechanism-coverage.md)：8 个 arm 与字节等价验证。
- [P4-2 目录变体机制判别联合](phase4-catalog-mechanism-union.md)：正式形状、迁移映射、验证与回滚边界。
- [ZZZ-HP 991bb0e 升级审计](zzz-hp-991bb0e-upgrade-audit.md)：`2628b32` → `991bb0e` 的逐条裁定与预期制品变化。
- [revision 53—56 伤害种类范围回归](revision-53-56-scope-regressions.md)：修订 54—56 的公开链路正反例。
- [菲欧妮静态伤害链补全](pheony-static-damage-completion.md)：#334—#337 的设计与验证记录。
- [包边界与联动发布](../specs/packages.md)：同版发布规则、安装与发布操作。
- [静态效果数据接入](../specs/data/zzz-hp-static-effects.md)：当前覆盖事实与规则修订。
- [静态快照规范](../specs/effects/static-snapshot.md)：来源优先级与固定基线。
- [数据消费契约](../specs/data/consumption.md)：公开类型、JSON 子路径与发布副本。
