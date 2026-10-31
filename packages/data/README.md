# @randomplay/data

`@randomplay/data` 正在按第一性原理重建。当前分支只保留 Nanoka 来源抓取代码、来源配置与对应测试；
数据读取 API、`integrated`/`definitions` 制品、生成与发布流程均已移除，待重建后重新提供。

## 本地抓取

在 Fairy 仓库根目录运行：

```bash
pnpm --filter @randomplay/data fetch:nanoka
```

该命令只用于源码工作区，`@randomplay/data` 当前不导出 npm CLI，也不发布包。
缓存写入被 Git 忽略的 `packages/data/raw/nanoka/`，不是权威快照。完整参数、缓存语义和验证边界见
[Nanoka 共享来源规范](https://github.com/LoTwT/fairy/blob/main/docs/specs/nanoka/source.md)。

## 检查

```bash
pnpm --filter @randomplay/data check
```

只运行当前保留代码的类型检查与 Nanoka 抓取测试。
