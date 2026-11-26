# Fairy

《绝区零》3.3 静态伤害计算项目。Wave 1 提供输入和增益契约、Nanoka 快照工具和规范化目录。伤害求值在 Wave 2 实现。

| Crate | 职责 |
| --- | --- |
| `fairy-schema` | 可序列化的输入、效果和目录类型，支持 WebAssembly |
| `fairy-formula` | 局外面板、直伤、异常和效果求值的模块边界 |
| `fairy-data` | 快照抓取、封存、离线校验和结构化提取 |
| `fairy-cli` | 本地命令行入口 |

从仓库根目录运行以下命令。

```sh
cargo run -p fairy-cli -- nanoka verify 3.3
cargo run -p fairy-cli -- data inspect 3.3
cargo run -p fairy-cli -- data normalize 3.3 -o data/raw/normalized-3.3.json
```

全新缓存可使用 `nanoka fetch 3.3` 抓取。已有完整原始文件可使用 `nanoka seal 3.3` 生成清单。抓取和封存要求目标尚未发布。

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p fairy-schema -p fairy-formula --target wasm32-unknown-unknown
```

项目规范从[文档索引](docs/index.md)进入。
