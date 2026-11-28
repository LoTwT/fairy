# 数据来源与快照

## 来源优先级

机制与常数以 P0 游戏实测为准。P1 使用 [NGA 机制导论](../references/zzz-data-introduction.txt)和可追溯的 NGA 3.x 考据解释底层机制。社区计算器对照也属 P1，优先核查 [ZZZ-HP](https://github.com/Nie7bai/ZZZ-HP/tree/d22699a7e1b8d25fab5ad1531055e9d58523a03c)，其次为 [zzz_calculator](https://github.com/ZztIsolation/zzz_calculator)。

社区计算器仅作事实核对，禁止移植其数据结构或站点兼容特例。游戏数据以 Nanoka 为源，缺失时可按上述顺序引用同版本、同实体范围的资料，保留来源和证据。机制分歧升级为 P0 实测，和缺失项一并登记于[待确认项](open-questions.md)。全局常数统一维护在[公式规范](formulas-3.3.md)。

## 抓取

唯一请求目的地为 `https://static.nanoka.cc` 的标准 HTTPS 443 端口，URL 使用以下三种形式。

```text
/manifest.json
/zzz/{version}/{entity}.json
/zzz/{version}/{language}/{entity}/{id}.json
```

从 manifest 的 `zzz.available` 选择显式版本。版本最多 128 个 ASCII 字符，首字符是字母、数字或下划线，其余可附加点、加号、连字符。索引 ID 使用最多 32 位规范十进制字符串。仅抓取 character、equipment、weapon、bangboo、monster、shiyu、simul、boss 八类索引及 zh、en 详情，索引决定完整详情集合。拒绝用户信息、显式端口、query、fragment、编码路径和路径穿越，并关闭重定向。

最多两个下载槽位，共享至少 250 毫秒的请求起始间隔。每次超时 30 秒，最多三次尝试，429、502、503、504 和部分传输错误可重试。优先读取 Retry-After 的秒数或 HTTP 日期，值无效或大于 30 秒时放弃重试。未提供 Retry-After 时，退避上限从 250 毫秒开始翻倍，实际等待在上限的一半与上限之间等量抖动。单响应 16 MiB、单轮 256 MiB、单索引 10000 条、单轮 25000 个资产。下载按流计入预算，失败重试前已读取的字节仍计入。

## 本地快照

快照目录是 `data/raw/nanoka/{version}/`，含原始 manifest、索引、各语言详情和 `snapshot.json`。抓取在同级暂存目录写入并检查完整文件集合，再以原子且排他方式发布版本目录。已有同名目录时退出。封存用于完整的本地导入，原子创建 `snapshot.json`。已封存版本只读。

`fairy-nanoka-snapshot/v1` 记录来源、版本、UTC 时间、来源清单哈希、实体和语言覆盖范围，以及按 ASCII 路径排列的文件条目。把除 `manifest.json` 外的文件写成 `sha256␠字节数␠相对路径\n`，按 ASCII 路径升序拼接后计算 SHA-256，得到 `snapshotId`。来源 manifest 仍做文件集合、字节数和哈希校验。

封存与离线验证都要求指定版本出现在本地 manifest 的 `zzz.available` 中。离线验证根据索引验证完整文件集合，检查清单、来源、版本、路径、字节数及 SHA-256，并拒绝额外目录、普通文件以外的成员和符号链接。快照及规范化输出仅供本地使用；原始响应和生成目录放在被 Git 忽略的缓存下。

## 规范化

当前输出以中文详情为原文来源。角色及邦布成长、装备属性、怪物变体、关卡参数和文本效果都以独立领域类型表示。基础数值以点数存储，已核对的万分位比率转换为比例。带来源格式的值保留原单位。遇到未核对的技能资源、模板或打击子段编码时保留原值与上下文。危局、式舆和临界的关卡敌人通过图鉴卡和变体 ID 关联抗性与等级曲线，战斗实例数值单独保留。

`data inspect` 输出实体数量、样本字段和问题分类。`data normalize` 另给出每条 `unresolved` 的原始文件、字段与原因。字段类型漂移应报错；合法的空或缺字段可按明确规则保留并登记。缺失数值不得自动填零。
