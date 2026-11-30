---
name: miyoushe-screenshot
description: Read Miyoushe ZZZ build-card screenshots into PII-free Fairy screenshot-draft JSON, run fairy-cli import reconciliation, locate single-disc read errors, and hand off verified AgentBuildInput to calc/analyze/optimize.
---

# 米游社绝区零战绩截图导入（3.3）

用于把用户上传的米游社战绩长图（或局部面板截图）转为脱敏后的 `screenshot-draft` JSON，再通过 `fairy-cli import --format screenshot-draft` 执行行级步长校验与局外面板交叉对账。完整字段规范见 [docs/specs/user-input.md](../../docs/specs/user-input.md#外部-json-导入)。

## 隐私红线

- **严禁抄录或落盘**截图顶部的昵称、UID、二维码等账号信息。
- 不要把原始用户截图或含 UID 的文件保存到仓库内；仅在临时路径或标准输入流程中处理脱敏后的纯数值草稿。

## 读图要点（避坑清单）

1. **代理人基础信息**：
   - 名称照抄中文全称（如 `零号·安比`、`叶瞬光`）。
   - 立绘右上角数字为影画等级 `mindscape`（无数字时为 `0`）。
   - 技能区从左到右依次为：`basic`（普攻）、`dodge`（闪避）、`assist`（支援）、`special`（特殊技）、`chain`（连携/终结技）、第 6 个图标为核心技显示编号。
   - **核心技编号直接填两位数字符串**（`"01"`..`"07"`），不要手工减一；导入器会自动映射为内部 `core_level`（`0..=6`）。
   - 影画 M3/M5 时照抄图面显示的最终等级（如 `14`、`16`），无需手工减 `2/4`。
   - **突破档位**：`LV.60` 无需填写；若为 `10/20/30/40/50` 级，留空 `promotion: null`，导入器会用图面面板白值自动反推。
2. **音擎**：
   - 抄写名称与 `LV.xx`。
   - **左下角 5 颗极小星标**表示精炼 `refinement`（亮星数 `1..=5`）。若放大后仍看不清，可暂填 `1` 并在汇报中请用户确认——**面板对账无法验证精炼等级**。
3. **顶部局外面板（`panel`）**：
   - 务必完整抄录，供 Rust 导入器交叉对账。
   - 生命值、攻击力、防御力尽量同时记录 `total`、`base`（白字）、`bonus`（绿字，去掉 `+` 号），例如 `{ "total": 2992, "base": 1642, "bonus": 1350 }`。
   - 百分比属性**必须保留 `%` 号**（如 `"67.4%"`、`"194.0%"`、`"40.0%"`）；非百分比填数字（如 `93`、`1.20`）。
   - 命破角色补充 `贯穿力`，锋御角色补充 `锐暴伤害`。
4. **驱动盘（`discs`）**：
   - 套装名直接抄中文（带 `[1]`..`[6]` 后缀亦可，导入器会自动核对槽位）。
   - **同名大小词条原样照抄并保留 `%`**：如 `{ "stat": "攻击力", "value": "9%" }` 与 `{ "stat": "攻击力", "value": "19" }`，不要自己改写属性键名。
   - 副词条旁的橙色 `+1` / `+2` / `+3` 徽章记入 `upgrade_count`（无徽章可省略或填 `0`），供 Rust 逐行锁定错读。
   - 若用户只给了顶部面板截图而无 6 盘，将 `discs` 置空并尽可能填写 `equipped_set_counts`（套装名到件数的映射），导入器会自动降级为 `AgentBuild::Panel`。

## 闭环验证流程

1. 将脱敏草稿写入临时文件（例如 `/tmp/draft.json`），执行：
   ```sh
   cargo run -p fairy-cli -- import \
     --format screenshot-draft \
     --input /tmp/draft.json \
     --bundle data/raw/bundle-3.3.json
   ```
   （若无运行包，去掉 `--bundle` 直接使用本地 Nanoka 3.3 快照与 `data/rules/3.3`。）
2. 检查输出中 `reports[0].status`：
   - `verified`：盘面行级校验与局外面板对账全部通过。
   - `mismatch`：按 `row_issues`（精确到几号盘第几行）和 `panel_checks`（含单档/2 件套差值提示）回到原图**只重读出错位置**，修正草稿后重跑直至 `verified`。
   - `panel_only`：已降级为面板模式，可直接送入 `calc` / `analyze`。
3. 向用户汇报导入结果时，**必须一并列出 `reports[0].review_items`**（特别是音擎精炼阶数和拥有潜能系统的角色潜能等级，避免静默误用默认值）。
4. 确认无误后，可用 `--agents-output` / `--inventory-output` 导出，直接接入 `calc`、`analyze` 或 `optimize`。
