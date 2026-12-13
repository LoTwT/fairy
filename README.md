# Fairy

《绝区零》静态伤害计算项目（当前已覆盖 **3.3 / 3.4** 规则包，默认版本 **3.4**）。支持手填面板或驱动盘配装、队伍增益、逐段伤害、附带结算、开关差值、词条边际收益与主词条对比。

| Crate | 职责 |
| --- | --- |
| `fairy-schema` | 可序列化的输入、效果和目录类型，支持 WebAssembly |
| `fairy-formula` | 四阶段面板、增益求值、十类伤害路径和静态招式组合 |
| `fairy-solver` | 伤害分析、词条对比、背包配装求解与外部 JSON 导入，支持 WebAssembly |
| `fairy-data` | 快照抓取、封存、离线校验、结构化提取和规则原文审计 |
| `fairy-cli` | 本地命令行入口 |
| `fairy-wasm` | 从静态运行包提供 WebAssembly JSON 接口，支持字节加载、目录索引、计算、开关差值、分析、配装求解、导入与预设 |

Web 静态工作台位于 `web/`（基于 Vue 3 + Vite + TypeScript + `fairy-wasm`，全量本地离线计算），开发与 Cloudflare Pages 部署见 [web/README.md](web/README.md)。

从仓库根目录运行以下命令。

```sh
cargo run -p fairy-cli -- nanoka verify 3.4
cargo run -p fairy-cli -- data inspect 3.4
cargo run -p fairy-cli -- data normalize 3.4 -o data/raw/normalized-3.4.json
cargo run -p fairy-cli -- data audit 3.4
cargo run -p fairy-cli -- data review-sheet 3.4 --entity equipment --missing-only
cargo run -p fairy-cli -- verify-golden --version 3.4
```

全新缓存可使用 `nanoka fetch 3.4` 抓取。已有完整原始文件可使用 `nanoka seal 3.4` 生成清单。抓取和封存要求目标尚未发布。不带 `--version` 运行 `verify-golden` 会同时校验 3.3 与 3.4 黄金目录（需要本机同时具备两版快照）。

`data review-sheet` 从本地快照生成待签收文本与规则覆盖清单。选项见[人工签收清单](docs/specs/rules-3.3.md#人工签收清单)。

从解析对照中取出朱鸢、丽娜、妮可的配队，比较妮可减防启用前后的结果。

```sh
jq '.[] | select(.name == "朱鸢丽娜妮可三人快照") | .input' data/golden/static-3.3.json > data/raw/zhuyuan.json
cargo run -p fairy-cli -- calc --input data/raw/zhuyuan.json --toggle-diff third/nicole.defense.c6
cargo run -p fairy-cli -- analyze --input data/raw/zhuyuan.json --slot second --rolls 1
```

分析命令输出格式化 JSON。比较口径与候选主词条见[伤害分析](docs/specs/analysis-and-optimizer.md)。

用背包 JSON 为指定槽位选出六件盘。可以附加套装、主词条和面板门槛。

```sh
cargo run -p fairy-cli -- optimize --input data/raw/zhuyuan.json --inventory <inventory.json> --slot first --top 10
```

背包格式、目标与精确搜索见[配装求解](docs/specs/analysis-and-optimizer.md#背包配装求解)。

生成静态运行包后，`calc`、`analyze`、`optimize` 和 `import` 都可以通过 `--bundle` 直接加载。打包格式与 WebAssembly 接口见[离线静态运行包](docs/specs/rules-3.3.md#离线静态运行包)。

```sh
cargo run -p fairy-cli -- data bundle 3.4 -o data/raw/bundle-3.4.json
cargo run -p fairy-cli -- calc --bundle data/raw/bundle-3.4.json --input data/raw/zhuyuan.json
```

导入 Enka.Network ZZZ 展柜、`zzz_calculator` 备份、通用驱动盘 JSON 或米游社截图草稿（`screenshot-draft`）后，`inventory.json` 可直接交给 `optimize --inventory`，`agents.json` 可直接配合 `preset`、`calc --agent` 或 `analyze --agent` 按内置排轴（含直伤/贯穿/锐化与异常/耀变/乱流/异放/极性紊乱 18 套专属轴）、3 人配队预设（`--team auto|<team-id>`）、危局/式舆场地与三选一增益（`--field` / `--field-stage` / `--field-buff`）及首领预设一键分析（支持 `--output-format markdown` 输出中文摘要报告）。支持格式、对账字段、预设参数与 WASM 用法见[外部 JSON 导入](docs/specs/user-input.md#外部-json-导入)。

```sh
cargo run -p fairy-cli -- import --input showcase.json --bundle data/raw/bundle-3.4.json --inventory-output inventory.json --agents-output agents.json
cargo run -p fairy-cli -- preset --list-fields 690511 --bundle data/raw/bundle-3.4.json
cargo run -p fairy-cli -- analyze --agent agents.json --team auto --field 690511 --field-stage 库萨里库 --field-buff 淬火 --bundle data/raw/bundle-3.4.json --output-format markdown
```

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p fairy-schema -p fairy-formula -p fairy-solver -p fairy-wasm --target wasm32-unknown-unknown
./scripts/build-web-wasm.sh --dev --with-local-bundle 3.4
pnpm --dir web typecheck && pnpm --dir web test
```

本地打包发布产物（`fairy-cli`、`fairy-wasm` 与 `SHA256SUMS.txt`，可选附带本地快照生成的离线运行包）：

```sh
./scripts/package-release.sh --with-bundle 3.4
```

项目规范从[文档索引](docs/index.md)进入。
