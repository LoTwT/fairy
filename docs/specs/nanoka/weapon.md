# Nanoka W-Engines 数据说明

## 状态

- 上游实体：`weapon`
- 状态：已完成代表性结构调研，可由共享抓取器抓取为快照
- 抓取器只执行[共享来源规范](source.md)第 8 节的轻量检查，不执行 W-Engines 字段级语义验证

## 资源

```text
GET https://static.nanoka.cc/zzz/{version}/weapon.json
GET https://static.nanoka.cc/zzz/{version}/{language}/weapon/{weaponId}.json
```

`weaponId` 从索引顶层 key 动态发现。当前详情语言为 `zh`、`en`。

## 已观察结构

- 索引是以 W-Engine ID 为 key 的普通对象。
- 索引记录包含图标编码、稀有度、分类、基础攻击力、副属性显示名、英文说明与 `zh`/`en`/`ja`/`ko` 名称；
  这些字段与详情是两个独立来源，同名值不要求相等，也不互相回退。抓取器不检查这些字段的存在性或类型。
- 详情包含基础信息、等级成长、突破、天赋和材料等嵌套结构。
- 部分成长数据使用以等级为 key 的对象。
- 材料字段包含紧凑的上游字符串语法；其中的 Item/Material ID 不属于当前登记实体。
- 本地化文本、富文本标记和展示资源路径在不同语言间可以不同。

调研时 `3.0` 索引包含 93 条记录，`3.1.12+17625891` 包含 95 条。当前抓取器不验证成长公式、材料语法或跨语言机器字段。

## 本地快照

```text
packages/data/raw/nanoka/{version}/
├── weapon.json
├── zh/weapon/{weaponId}.json
└── en/weapon/{weaponId}.json
```

目录是第 7 节定义的不可变快照；快照清单记录完整文件集合，抓取失败不会留下部分目录。成员集合由选定来源版本
`weapon.json` 的顶层 key 决定，不扫描详情目录推断。本层不解析材料字符串、不换算百分比、不解释成长公式或天赋
计算效果。
