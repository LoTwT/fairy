# Fairy

《绝区零》的确定性计算与数据包。`@randomplay/core` 负责公式、效果求值和静态动作伤害计算；
`@randomplay/data` 正在按第一性原理重建，当前只保留 Nanoka 来源抓取代码与测试。

## 开始使用

Node 要求 `>=24.11.0`，使用 ESM。安装方式、旧版升级和发布流程见[包边界与联动发布](docs/specs/packages.md)。
data 重建期间不发布，也不提供数据读取、`integrated`/`definitions` 制品或浏览器消费入口。

core 的完整静态计算示例仍可在 [core 文档](docs/specs/core/static-calculation.md#完整计算示例)查看；
其中依赖 data 读取入口的部分在 data 重建完成前不可运行。底层公式见 [core README](packages/core/README.md)，
全部文档以 [docs/index.md](docs/index.md) 为入口。

## 抓取 Nanoka 本地缓存

维护来源数据时，在仓库根目录运行：

```bash
pnpm --filter @randomplay/data fetch:nanoka
```

缓存写入被 Git 忽略的 `packages/data/raw/nanoka/`，不是权威快照，也不进入 npm 包。
参数、缓存语义和验证边界见 [Nanoka 共享来源规范](docs/specs/nanoka/source.md) 与
[data README](packages/data/README.md)。
