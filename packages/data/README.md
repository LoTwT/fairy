# @randomplay/data

`@randomplay/data` 正在按第一性原理重建。当前分支只保留 Nanoka 来源抓取代码、来源配置与对应测试；
数据读取 API、`integrated`/`definitions` 制品、生成与发布流程均已移除，待重建后重新提供。

## 本地抓取与快照

在 Fairy 仓库根目录运行：

```bash
pnpm --filter @randomplay/data fetch:nanoka
pnpm --filter @randomplay/data verify:nanoka <version>
pnpm --filter @randomplay/data seal:nanoka <version>
```

`fetch:nanoka` 支持 `--channel live|latest`、`--version <version>` 和 `--entity <entity>`。成功后在
被 Git 忽略的 `packages/data/raw/nanoka/<version>/` 写入完整快照和 `snapshot.json`；目标版本目录已存在时
拒绝覆盖，失败时不会留下部分目录。

`verify:nanoka <version>` 离线重算快照中的全部文件摘要，检查缺失、多余文件和多余目录，并输出
`snapshotId`。`seal:nanoka <version>` 离线把没有 `snapshot.json` 的旧格式缓存目录封存为快照。

这些命令只用于源码工作区，`@randomplay/data` 当前不导出 npm CLI，也不发布包。完整参数、快照清单格式和
验证边界见 [Nanoka 共享来源规范](https://github.com/LoTwT/fairy/blob/main/docs/specs/nanoka/source.md)。

## 检查

```bash
pnpm --filter @randomplay/data check
```

只运行当前保留代码的类型检查与 Nanoka 抓取测试。
