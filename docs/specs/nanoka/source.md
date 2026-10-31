# Nanoka 共享来源规范

## 状态

- 状态：快照式抓取、离线校验与旧缓存封存已实现
- 当前范围：版本发现与选择、安全 HTTP 请求、实体索引发现、`zh/en` 详情抓取、不可变快照写入、快照校验和旧格式目录封存
- 抓取器明确不包含：运行时数据模型、字段级语义验证、跨实体验证、离线重放、下游制品构建和跨机器分发
- 适用包：`@randomplay/data`
- 数据来源：Nanoka ZZZ 静态数据
- 实体入口：[Nanoka 数据源规范索引](index.md)

## 1. 来源

Nanoka 前端直接使用 `static.nanoka.cc` 提供的版本化 JSON：

- 版本入口：`https://static.nanoka.cc/manifest.json`
- 数据根路径：`https://static.nanoka.cc/zzz/{version}/`

这些文件无需登录或 API key，但不是上游承诺长期兼容的正式 API。本项目当前只将其作为可重新获取的公开来源，不把本地副本视为权威制品。

### 已确认的图片地址规则

2026-09-14 核对 [Nanoka 站点](https://zzz.nanoka.cc/)加载的前端图片处理与资源前缀定义。
当时对应的 bundle 标识为 `_app/immutable/chunks/zzz.db75fd6b.js` 和
`_app/immutable/chunks/zzz.e60bf9a8.js`，仅作为历史定位记录；内容哈希随部署变化，不是稳定引用地址。
对于已确认的、以 `.png`
结尾的非空来源图片路径，去掉首尾空白和原目录，将文件扩展名改为 `.webp`，再添加当前站点的固定资源前缀。
以下是该输入范围内的等价拼接规则，不是包的公开 API：

```ts
const fileName = sourcePath.trim().split("/").pop()!
const imageUrl = `https://static.nanoka.cc/assets/zzz/${fileName.replace(/\.png$/i, ".webp")}`
```

例如，来源值 `UI/Sprite/A1DynamicLoad/IconRoleCircle/UnPacker/IconRoleCircle01.png` 对应
[IconRoleCircle01.webp](https://static.nanoka.cc/assets/zzz/IconRoleCircle01.webp)。地址不包含原来的
`UI/Sprite/...` 目录、来源版本号或语言。

同日通过 HTTP HEAD 复核 `IconRoleCircle01.webp`、`IconInterKnotRole0001.webp`、`IconCrit.webp`、
`IconFrost.webp`，四个地址均返回 `200` 和 `Content-Type: image/webp`。这记录的是这些样例在核对时的结果。

raw 保留原始资源值；完整 URL 属于消费时派生的访问地址。上述规则不适用于
`live2_d` 等无图片扩展名的动画资源标识：例如 `UISpine_Yidhari`，代理人页面将其用于 `.skel`、`.atlas`
资源并交给 Spine 查看器；当时的代理人前端加载代码位于 `_app/immutable/nodes/9.6a28401a.js`。
记录资源地址不改变第 3 节的抓取范围。

复核时从站点进入代理人页面，在浏览器开发者工具中查看实际加载的脚本，搜索
`static.nanoka.cc`、`/assets/zzz` 及 `.webp`，沿调用关系确认资源前缀、取文件名和替换扩展名的处理；
动画资源另查 `.skel`、`.atlas` 的请求与加载代码。记录核对日期和当次 bundle 标识，并用上述图片样例
检查实际响应。此过程用于复核当前行为，不能凭新部署的代码重建旧 bundle；本仓库未归档旧脚本正文。

## 2. 目标

共享抓取器负责：

1. 从上游 manifest 发现可用版本。
2. 默认选择正式服版本，并允许选择 `latest` 或明确版本。
3. 只访问固定 HTTPS host 和已登记资源路径。
4. 对超时、并发、请求频率、重试、单响应大小及单次抓取规模设置上限。
5. 从实体索引动态发现详情 ID。
6. 将成功获取的原始响应字节写入暂存目录，通过轻量检查后生成快照清单并原子发布为不可变快照。
7. 离线校验既有快照，并把没有快照清单的旧格式缓存目录封存为快照。
8. 抓取器保持为仓库内部工具，raw 快照不进入 npm 包；本包不定义公开数据消费 API。

## 3. 非目标

本节非目标限于共享抓取器。抓取器当前不实现：

- 条件请求、`304` 复用或跨运行内容漂移检测；
- 历史 manifest schema 兼容或迁移；
- 多实体组合发布、carried-forward、版本锁、备份或回滚；
- Zod、JSON Schema 或等价的运行时字段模型；
- 字段级业务语义、跨语言一致性或跨实体引用验证；
- 清洗、重命名、裁剪或转换为 `@randomplay/core` 输入；
- 图片和其他静态资源；
- 定时任务、CI 在线抓取或自动遍历全部历史版本；
- 原始数据、快照或清洗数据的 Git、npm 或制品存储分发。

## 4. 版本 manifest

```text
GET https://static.nanoka.cc/manifest.json
```

抓取器依赖以下最小结构：

```json
{
  "zzz": {
    "live": "3.0",
    "latest": "3.1.12+17625891",
    "available": ["3.0", "3.1.5+17516165", "3.1.12+17625891"]
  }
}
```

规则：

- `live`、`latest` 必须是 `available` 的成员；
- `available` 必须非空、无重复项和 ASCII 大小写冲突；
- 版本号只允许安全 ASCII 字符，长度不超过实现上限；
- 抓取器不得依赖示例中的具体版本值。

## 5. 版本选择

CLI 支持：

```text
--channel live
--channel latest
--version <available-version>
```

`--channel` 和 `--version` 互斥。交互终端中未提供参数时展示 `available` 列表；非交互终端默认使用 `live`。用户确认版本前，除 manifest 外不得抓取版本资源。

## 6. 实体资源

当前登记实体按以下稳定顺序处理：

```text
character
equipment
weapon
bangboo
monster
shiyu
simul
boss
```

每个实体使用：

```text
GET /zzz/{version}/{entity}.json
GET /zzz/{version}/{language}/{entity}/{entityId}.json
```

当前语言为 `zh`、`en`。详情 ID 只从相应索引顶层 key 动态发现，不从 manifest 的新增记录或其他实体推导。

无 `--entity` 时抓取全部登记实体；一个或多个 `--entity` 只抓取并发布指定实体的快照。定向抓取不要求本地已有其他实体，也不构建完整组合结果。

## 7. 本地快照

快照位于：

```text
packages/data/raw/nanoka/{version}/
├── snapshot.json
├── manifest.json
├── {entity}.json
├── zh/{entity}/{entityId}.json
└── en/{entity}/{entityId}.json
```

写入流程：

1. 抓取器先在同级暂存目录 `raw/nanoka/.staging-{version}-{uuid}/` 写入全部资源；版本号必须以 ASCII 字母、数字或下划线开头，因此暂存目录名不会与版本目录冲突。
2. 本批次全部资源成功并通过第 8 节的轻量检查后，才生成 `snapshot.json`。
3. `snapshot.json` 写入暂存目录后，暂存目录原子重命名为 `raw/nanoka/{version}/`。
4. 任一步失败时删除暂存目录，不留下部分结果或目标版本目录。

快照语义：

- 文件保留远端响应原始字节；`snapshot.json` 记录本快照的完整文件集合。
- `raw/nanoka/{version}/` 一旦存在即不可变：再次对同一版本执行 `fetch` 一律拒绝，无论目标目录是否已有 `snapshot.json`，也不提供覆盖开关。错误会提示移走或删除现有目录，或选择其他版本。
- `--entity` 子集抓取仍允许，产物是只含所选实体的快照；清单的 `entities` 记录实际实体类别。
- `packages/data/raw/` 被 Git 精确忽略；快照不进入 npm，也不通过项目机制分发。
- 快照是后续处理的固定输入；消费者以快照清单和实体索引为发现边界，不枚举目录推断资源集合。

快照路径由经过验证的版本、登记实体、固定语言和规范数字 ID 构造，不接受用户提供的任意路径。

### 快照清单

`snapshot.json` 的字段：

| 字段                     | 含义                                                            |
| ------------------------ | --------------------------------------------------------------- |
| `format`                 | 固定为 `fairy-nanoka-snapshot/v1`                               |
| `sourceId`               | 来源标识，当前为 `nanoka-zzz`                                   |
| `version`                | 快照目录对应的上游版本                                          |
| `upstreamManifestSha256` | `manifest.json` 原始字节的 sha256                               |
| `origin`                 | `fetch`（在线抓取）或 `seal`（离线封存）                        |
| `capturedAt`             | 仅 `origin: "fetch"`：抓取完成时间，ISO 8601 UTC                |
| `sealedAt`               | 仅 `origin: "seal"`：封存时间，ISO 8601 UTC；与抓取时间明确区分 |
| `languages`              | 快照包含的详情语言                                              |
| `entities`               | 实际抓取或封存的实体类别                                        |
| `files`                  | 除 `snapshot.json` 外的全部文件，按 `path` 升序                 |
| `snapshotId`             | 数据文件的规范化 sha256（不含 `manifest.json`）                 |

`files` 每项包含相对路径 `path`（以 `/` 分隔、不含 `..`）、`sha256` 和字节数 `bytes`。

`snapshotId` 表示该版本 raw 数据内容的身份，只由**数据文件**（实体索引与各语言详情）计算，
排除全局上游清单 `manifest.json`：

```text
1. 从 files 中排除 manifest.json；
2. 将剩余数据文件按 path 的 ASCII 升序排序；
3. 每项写成一行 `${sha256} ${bytes} ${path}\n`（十进制字节数，字段间一个空格）；
4. 按顺序拼接全部行，编码为 UTF-8；
5. 对拼接结果取 sha256，输出小写十六进制。
```

`manifest.json` 包含 `live`、`latest` 和 `available` 等全局状态，上游发布任意新版本都会改变其内容。
若把它纳入 `snapshotId`，同一版本、数据完全相同的两次抓取会得到不同身份，无法用于检测版本数据漂移。
因此它仍列入 `files` 并保留 `sha256`、`bytes`，由 `verify` 照常校验完整性，`upstreamManifestSha256`
继续记录本次抓取或封存使用的具体清单；它只是不参与 `snapshotId`。

### 本地观察引用

规范引用既有快照时，记录包含版本、语言和实体 ID 的上游相对资源路径
（如 `zzz/3.1/en/character/1291.json`），并使用 JSON Pointer 定位字段或数组成员。资源路径相对于
第 1 节的静态来源，不表示仓库包含该文件，也不承诺上游继续保留该版本或原始内容。

不得把被 Git 忽略的快照写成仓库文件链接，或使用快照行号作为可长期复现的证据锚点。同一版本快照
不可重建；重新抓取只能产生新的上游版本快照。记录定位信息不改变第 12 节关于原始数据分发的边界。

## 8. 轻量输入检查

抓取器只执行完成资源发现所必需的检查：

- 响应必须是非空、有效 UTF-8 和有效 JSON；
- manifest 满足第 4 节的最小结构；
- 实体索引必须是非空普通对象；
- 索引 key 必须是规范十进制实体 ID，索引值必须是普通对象；
- 详情 JSON 顶层必须是普通对象。

这些检查不等价于数据模型验证。抓取器不保证字段存在、类型稳定、跨语言相等、引用闭合或业务公式正确。

## 9. HTTP 与资源边界

请求要求：

- 只允许 HTTPS；
- host 固定为 `static.nanoka.cc`；
- 禁止凭据、端口、query、fragment、路径穿越和未知实体路径；
- 重定向不自动跟随；
- 使用固定 User-Agent；
- 限制请求启动间隔、超时、重试次数和退避时间；
- 只重试来源配置列出的暂时性状态；每个状态码必须是 `100`–`599` 的整数，由测试约束；
- `Retry-After` 不得突破最大等待时间，且不叠加抖动；
- 在读取流时执行单响应字节硬上限。

指数退避使用等量抖动：第 `n` 次重试的上限为
`min(initialRetryDelayMs * 2 ** (n - 1), maximumRetryDelayMs)`，实际延迟均匀落在
`[上限 / 2, 上限]`（向下取整）。随机源可注入，测试使用固定序列保持确定性。

请求并发只由 HTTP 客户端的槽位上限 `maxConcurrency` 决定。抓取器的任务调度窗口只限制同时挂起的
详情任务数，用于避免一次性创建海量 Promise，不构成第二个请求并发上限。

单次抓取还限制：

- 每实体最多发现的记录数；
- 本轮最多抓取的资源数；
- 本轮累计响应字节数。

这些限制用于约束网络和本机资源消耗，不用于替代第 11 节的快照校验。

## 10. 模块边界

```text
packages/data/
├── src/
│   └── nanoka-identity.ts
├── scripts/
│   ├── terminal.ts
│   ├── nanoka-source.ts
│   └── nanoka/
│       ├── source.ts
│       ├── policy.ts
│       ├── http.ts
│       ├── fetch.ts
│       └── snapshot.ts
└── raw/nanoka/                # ignored local snapshots
```

- `source.ts`：来源配置的单一事实来源。以带类型的常量保存 URL、allowlist、语言、请求和单次抓取限制，并保留 `contentSignals`（2026-07-26 观测）与缓存政策（不提交、不发布、再分发需复核）事实。
- `policy.ts`：登记实体、manifest、版本、URL 和路径策略，以及抓取与封存共用的轻量输入检查。语言及实体 ID 复用包内 `src/nanoka-identity.ts`。
- `http.ts`：节流、槽位并发、超时、有限重试与抖动、响应字节读取。
- `fetch.ts`：索引发现、详情抓取、暂存目录写入和快照发布。
- `snapshot.ts`：快照清单格式、`snapshotId`、`verify` 与 `seal`，以及默认快照根目录。
- `nanoka-source.ts`：CLI、交互选择、进度和结果输出。
- `terminal.ts`：所有命令入口共用的终端错误转义与长度限制，不依赖抓取 CLI 或 HTTP 客户端。

## 11. CLI

以下命令只供 Fairy 源码工作区使用，应在仓库根目录运行。`@randomplay/data` 不向 npm 消费者导出 CLI。

```bash
pnpm --filter @randomplay/data fetch:nanoka
pnpm --filter @randomplay/data fetch:nanoka --channel latest
pnpm --filter @randomplay/data fetch:nanoka --version <version>
pnpm --filter @randomplay/data fetch:nanoka --entity <entity>
pnpm --filter @randomplay/data verify:nanoka <version>
pnpm --filter @randomplay/data seal:nanoka <version>
```

### 11.1 `fetch`

`fetch` 按第 5、6 节选择版本和实体，把本批次资源写入暂存目录，生成快照清单后原子发布到
`raw/nanoka/<version>/`。成功输出实体记录数、本次资源与字节数、快照目录和 `snapshotId`。
目标版本目录已存在时命令失败，不写入任何文件。

### 11.2 `verify <version>`

`verify` 不联网。它读取 `raw/nanoka/<version>/snapshot.json`，重新计算清单中每个文件的 sha256
和字节数，并检查目录中没有缺失文件、清单之外的多余文件或多余目录，也没有符号链接等非普通文件。
校验通过时输出 `snapshotId`；
任何不一致都以非零退出码失败并列出问题。

### 11.3 `seal <version>`

`seal` 不联网，用于把没有 `snapshot.json` 的旧格式缓存目录封存为快照。封存前必须校验：

- `manifest.json` 存在，并通过第 4、8 节检查；
- 全部登记实体索引存在，并通过第 8 节检查；
- 索引中每个 ID 在每种语言下都有详情，且详情通过第 8 节检查；
- 目录中不存在清单之外的文件或目录，包括旧临时文件；存在时失败并列出，不自动删除。

校验通过后写入 `origin: "seal"`、含 `sealedAt` 的 `snapshot.json`。目录已有 `snapshot.json`
时拒绝封存。

### 终端错误文本

抓取、校验和封存命令在入口捕获失败，只输出错误 message，不默认展开堆栈或嵌套 cause。
[共享终端模块](../../../packages/data/scripts/terminal.ts) 将 C0/C1 控制字符、DEL、阿拉伯字母标记、方向标记、
行/段分隔符及双向控制字符转为可见的 `\u{xxxx}` 文本。每条错误最多处理前 4096 个 Unicode 码点，
超出时添加 `…`；转义后每个码点最多占 8 个字符。错误保留预算内的资源、实体、语言与字段定位，
只在 stderr 的命令错误行结尾添加真实换行。该限制仅用于终端显示，不修改快照或库的结构化异常。
抓取命令继续使用原错误前缀、进度和成功输出方式。
stdout 管道关闭等异步输出错误使用同一错误出口，退出码为 1；不回滚已经原子发布的快照写入。

## 12. 包边界与再分发

- `@randomplay/data` 不依赖 `@randomplay/core`；
- 当前包不发版，也不向 npm 消费者提供数据导出；
- raw 快照不进入 Git 或 npm；
- 若未来需要提交、上传或再分发数据，必须重新评审上游政策、存储成本和制品契约。

### 分发复核记录

2026-09-17 至 2026-10-03，在接入驱动盘、WEngine、Bangboo、Monster、Shiyu、Boss、Simul 类别以及把来源版本从
3.1 升级到 3.2 前，分别按本节重新复核。各次结论一致：

- **上游政策**：`https://zzz.nanoka.cc/` 页面声明 `<meta name="robots" content="index, follow">` 和
  "Feature-rich game database made for players"，未发现使用条款、再分发授权或禁止性声明；
  `https://static.nanoka.cc/manifest.json` 匿名可访问，与登记的 `contentSignals`
  （`search: yes`、`use: reference`、`aiTrain: no`，2026-07-26 观测）一致。不把公开可访问当作再分发授权。
- **版本观察**：2026-09-18/19 复核时 `live` 为 3.2、`latest` 为 3.3.2+18921567，`available` 仍包含当时使用的
  3.1；2026-10-03 复核时 `live` 为 3.2、`latest` 为 3.3.4+19304006、`available` 为
  `["3.2", "3.3.4+19304006"]`，抓取按第 5 节固定 `--version 3.2` 完成。
- **分发边界**：raw 始终被 Git 精确忽略，未进入 Git 或 npm；上述类别接入和版本升级没有扩大再分发范围。
  若未来提交、上传、镜像或再分发 raw 或派生数据，仍须按本节重新评审。

## 13. 验证范围

自动化测试覆盖：

- manifest 和版本选择；
- URL allowlist 与路径安全；
- HTTP 并发、节流、超时、重试、重定向和响应大小，其中超时测试确认配置值用于生成中止信号，并验证中止错误进入请求失败链路；
- 可注入的退避抖动，固定随机序列时延迟确定；
- 来源配置中的 `retryableStatuses` 均为 `100`–`599` 的整数；
- 通用索引发现与基础 JSON/object 检查；
- 单次抓取记录、资源和字节预算，资源数或累计字节超限时不得发布快照；
- 快照成功写入、清单字段、文件摘要与路径排序，以及 `snapshotId` 的确定性计算；
- 数据文件相同但 `manifest.json` 不同时 `snapshotId` 相同，任一数据文件变化时 `snapshotId` 不同；
- 中途失败时删除暂存目录且不留下目标版本目录；
- 目标版本目录已存在（无论是否含 `snapshot.json`）时拒绝写入；
- `verify` 接受一致快照，并报告摘要篡改、缺失文件、多余文件和多余目录；
- `seal` 的成功封存、缺详情、多余文件、无效输入和已封存目录拒绝；
- raw 快照不进入 npm tarball，抓取器及快照不进入公开 API。

不测试或承诺已列入第 3 节的非目标。
