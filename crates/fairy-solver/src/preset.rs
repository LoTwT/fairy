//! Built-in 3.3 rotation, team, and enemy presets for one-step calculation assembly.

use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU32,
};

use anyhow::{Context, Result, bail, ensure};
use fairy_formula::{anomaly, direct::enemy_defense, pipeline::Engine};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentRecord, AgentSlot, AgentTraining, BangbooInput,
    BuffControlOverride, CalculationInput, ComboEntry, DamageSegment, DamageType, Element,
    EnemyOverrides, EnemyParameters, EnemySpec, EntityId, FieldBuffAvailability, FieldMode,
    FieldOverrides, FieldPreset, FieldSpec, FieldStage, FormulaPolicy, HitAttribution, HitContext,
    NormalizedCatalog, PanelInput, Preset, RadianceSample, RuleCatalog, RuleSource, RuleUnlock,
    SkillComboSpec, SkillSpec, SkillTag, Specialty, StatKey, StatSheet, TeamInput,
};
use serde::{Deserialize, Serialize};

pub const DEFAULT_ROTATION: &str = "auto";
pub const DEFAULT_TEAM: &str = "auto";
pub const DEFAULT_ENEMY: &str = "boss-70";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PresetRequest {
    pub first: AgentBuildInput,
    #[serde(default)]
    pub second: Option<AgentBuildInput>,
    #[serde(default)]
    pub third: Option<AgentBuildInput>,
    #[serde(default)]
    pub bangboo: Option<BangbooInput>,
    #[serde(default)]
    pub rotation: Option<String>,
    #[serde(default)]
    pub team: Option<String>,
    #[serde(default)]
    pub enemy: Option<String>,
    #[serde(default)]
    pub field: Option<FieldSpec>,
    #[serde(default)]
    pub field_buffs: Vec<String>,
    #[serde(default)]
    pub target_stunned: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PresetOutput {
    pub agent: String,
    pub agent_id: EntityId,
    pub rotation_id: String,
    pub rotation_name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub team_members: Vec<TeamMemberSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enabled_buffs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_label: Option<String>,
    pub enemy_label: String,
    pub input: CalculationInput,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FieldPresetCatalog {
    pub presets: Vec<FieldPresetSummary>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FieldPresetSummary {
    pub id: String,
    pub mode: FieldMode,
    pub name: Option<String>,
    pub starts_at: Option<String>,
    pub ends_at: Option<String>,
    pub has_structured_rules: bool,
    pub stages: Vec<FieldStageSummary>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FieldStageSummary {
    pub id: String,
    pub name: Option<String>,
    pub level: u16,
    pub default_enemy: Option<FieldEncounterSummary>,
    pub buff_groups: Vec<FieldBuffGroupSummary>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FieldEncounterSummary {
    pub enemy_preset_id: String,
    pub name: String,
    pub level: u16,
    pub hp: f64,
    pub defense: f64,
    pub weakness: Vec<Element>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FieldBuffGroupSummary {
    pub group_id: String,
    pub short_id: String,
    pub name: String,
    pub label: String,
    pub selectable: bool,
    pub default_enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TeamMemberSummary {
    pub slot: AgentSlot,
    pub agent_id: EntityId,
    pub agent_name: String,
    pub source: TeamMemberSource,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamMemberSource {
    Provided,
    BaselineTemplate,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AgentPresetCatalog {
    pub agent: String,
    pub agent_id: EntityId,
    pub rotations: Vec<RotationSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub teams: Vec<TeamPresetSummary>,
    pub skills: Vec<SkillSummary>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TeamPresetSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub rotation_id: String,
    pub members: Vec<TeamPresetMemberRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TeamPresetMemberRef {
    pub slot: AgentSlot,
    pub agent_id: EntityId,
    pub agent_name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RotationSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub hits: Vec<RotationStepSummary>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RotationStepSummary {
    pub skill_id: EntityId,
    pub skill_name: String,
    pub repetitions: u32,
    pub target_stunned: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SkillSummary {
    pub id: EntityId,
    pub name: String,
    pub damage_type: DamageType,
    pub element: Element,
    pub tags: Vec<SkillTag>,
    pub total_multiplier: f64,
    #[serde(default, skip_serializing_if = "RuleUnlock::is_empty")]
    pub unlock: RuleUnlock,
}

#[derive(Clone, Copy)]
enum StepKind {
    /// Ordinary catalog skill owned by `AgentSlot::First`.
    CatalogDirect(u64),
    /// Catalog anomaly-path skill owned by `AgentSlot::First` (`Anomaly` / `Disorder` / `PolarityDisorder`).
    CatalogSelfAnomaly {
        skill_id: u64,
        remaining_seconds: Option<f64>,
    },
    /// Remiel Radiance skill (`20015810`); attaches self Lumen sample plus first non-Lumen ally sample when teamed.
    RemielRadiance(u64),
    /// Vivian Abloom AnomalyRelease (`20013310`..`20013314`); automatically matches second slot's element when eligible.
    VivianRelease,
    /// Explicit synthetic anomaly or disorder event (for agents without a catalog anomaly skill entry).
    SyntheticAnomaly {
        skill_id: u64,
        name: &'static str,
        damage_type: DamageType,
        element: Element,
        remaining_seconds: Option<f64>,
    },
    /// Explicit Turbulence event when both a Wind trigger (`1561`) and a non-Wind provider with baseline exist.
    ConditionalTurbulence { remaining_seconds: f64 },
}

struct CuratedStep {
    kind: StepKind,
    repetitions: u32,
    target_stunned: bool,
}

const fn direct_step(skill_id: u64, repetitions: u32, target_stunned: bool) -> CuratedStep {
    CuratedStep {
        kind: StepKind::CatalogDirect(skill_id),
        repetitions,
        target_stunned,
    }
}

struct CuratedRotation {
    agent_id: u64,
    id: &'static str,
    name: &'static str,
    description: &'static str,
    steps: &'static [CuratedStep],
    default_groups: &'static [&'static str],
}

const CURATED_ROTATIONS: &[CuratedRotation] = &[
    CuratedRotation {
        agent_id: 1381,
        id: "aftershock-burst",
        name: "零号·安比 · 追击爆发轴",
        description: "电击穿普攻 + 强化特殊技 + 3次白雷追击 + 雷殛 + 失衡连携与终结技",
        steps: &[
            direct_step(1381001, 1, false),
            direct_step(1381005, 1, false),
            direct_step(22381002, 3, false),
            direct_step(1381004, 1, false),
            direct_step(1381008, 1, true),
            direct_step(1381009, 1, true),
        ],
        default_groups: &[],
    },
    CuratedRotation {
        agent_id: 1431,
        id: "mingxin-burst",
        name: "叶瞬光 · 明心境爆发轴",
        description: "明心境分水行 + 斩流光·灭 + 6剑势飞光 + 归尘 + 失衡连携与斩妄开天终结技",
        steps: &[
            direct_step(1431003, 1, false),
            direct_step(1431006, 1, false),
            direct_step(1431011, 1, false),
            direct_step(1431012, 1, false),
            direct_step(1431016, 1, true),
            direct_step(1431018, 1, true),
        ],
        default_groups: &[],
    },
    CuratedRotation {
        agent_id: 1371,
        id: "sheer-burst",
        name: "仪玄 · 贯穿双大爆发轴",
        description: "霄云劲普攻 + 墨痕化形 + 凝云术 + 失衡连携与双终结技",
        steps: &[
            direct_step(1371001, 1, false),
            direct_step(1371005, 1, false),
            direct_step(1371006, 1, false),
            direct_step(1371010, 1, true),
            direct_step(1371011, 1, true),
            direct_step(1371012, 1, true),
        ],
        default_groups: &[],
    },
    CuratedRotation {
        agent_id: 1091,
        id: "frost-burst",
        name: "星见雅 · 霜月蓄力爆发轴",
        description: "风花后三段 + 2次三段蓄力霜月 + 飞雪强化特殊技 + 失衡连携与名残雪终结技",
        steps: &[
            direct_step(1091002, 1, false),
            direct_step(1091003, 2, false),
            direct_step(1091005, 1, false),
            direct_step(1091008, 1, true),
            direct_step(1091009, 1, true),
        ],
        default_groups: &[],
    },
    CuratedRotation {
        agent_id: 1321,
        id: "chain-burst",
        name: "伊芙琳 · 多连携爆发轴",
        description: "割弦后两段 + 束裂式终型 + 3次失衡月辉丝连携 + 终结技",
        steps: &[
            direct_step(1321002, 1, false),
            direct_step(1321008, 1, false),
            direct_step(1321011, 3, true),
            direct_step(1321012, 1, true),
        ],
        default_groups: &[],
    },
    CuratedRotation {
        agent_id: 1241,
        id: "burst-window",
        name: "朱鸢 · 失衡爆发轴",
        description: "失衡窗口内 2次以太强化霰弹 + 全弹连射 + 歼灭模式连携 + 歼灭模式MAX终结技",
        steps: &[
            direct_step(1241002, 2, true),
            direct_step(1241004, 1, true),
            direct_step(1241008, 1, true),
            direct_step(1241009, 1, true),
        ],
        default_groups: &[],
    },
    CuratedRotation {
        agent_id: 1581,
        id: "radiance-burst",
        name: "蕾米埃尔 · 垂虹耀变爆发轴",
        description: "2次垂虹 + 2次垂虹耀变（带非流明队友时自动含本人流明+队友双虚曜样本）+ 曙色颂 + 失衡连携与终结技",
        steps: &[
            direct_step(1581003, 2, false),
            CuratedStep {
                kind: StepKind::RemielRadiance(20015810),
                repetitions: 2,
                target_stunned: false,
            },
            direct_step(1581006, 1, false),
            direct_step(1581010, 1, true),
            direct_step(1581011, 1, true),
        ],
        default_groups: &[
            "remiel.phase_flow.state",
            "remiel.phase_flow.damage",
            "remiel.additional.illusion",
        ],
    },
    CuratedRotation {
        agent_id: 1641,
        id: "charred-anomaly",
        name: "菲欧妮 · 灼蚀异常爆发轴",
        description: "开启灼蚀异常暴击：焚罪 + 坠阳 + 烬火追魂 + 10跳灼烧异常 + 失衡连携与终结技（搭档维琳娜时自动追加乱流段）",
        steps: &[
            direct_step(1641003, 1, false),
            direct_step(1641007, 1, false),
            direct_step(1641013, 1, false),
            CuratedStep {
                kind: StepKind::SyntheticAnomaly {
                    skill_id: 30016410,
                    name: "灼烧异常（10跳对照）",
                    damage_type: DamageType::Anomaly,
                    element: Element::Fire,
                    remaining_seconds: None,
                },
                repetitions: 10,
                target_stunned: false,
            },
            CuratedStep {
                kind: StepKind::ConditionalTurbulence {
                    remaining_seconds: 5.0,
                },
                repetitions: 1,
                target_stunned: false,
            },
            direct_step(1641011, 1, true),
            direct_step(1641012, 1, true),
        ],
        default_groups: &["pheony.core.charred"],
    },
    CuratedRotation {
        agent_id: 1561,
        id: "turbulence-support",
        name: "维琳娜 · 广域气旋乱流轴",
        description: "扬清 + 三重绝息 + 失衡连携与终结技（队内存在非风异常提供者时自动触发显式乱流段并启用两层风蚀）",
        steps: &[
            direct_step(1561003, 1, false),
            direct_step(1561004, 1, false),
            CuratedStep {
                kind: StepKind::ConditionalTurbulence {
                    remaining_seconds: 5.0,
                },
                repetitions: 1,
                target_stunned: false,
            },
            direct_step(1561008, 1, true),
            direct_step(1561009, 1, true),
        ],
        default_groups: &["velina.core.cyclone", "velina.erosion"],
    },
    CuratedRotation {
        agent_id: 1331,
        id: "abloom-release",
        name: "薇薇安 · 异放爆发轴",
        description: "2次悬落 + 堇花悼亡 + 2次异放（带队自动匹配二号位元素，单人默认以太异放）+ 失衡连携与终结技",
        steps: &[
            direct_step(1331004, 2, false),
            direct_step(1331006, 1, false),
            CuratedStep {
                kind: StepKind::VivianRelease,
                repetitions: 2,
                target_stunned: false,
            },
            direct_step(1331009, 1, true),
            direct_step(1331010, 1, true),
        ],
        default_groups: &[],
    },
    CuratedRotation {
        agent_id: 1221,
        id: "polarity-disorder",
        name: "月城柳 · 极性紊乱爆发轴",
        description: "上弦三四五段 + 2次月华流转 + 2次极性紊乱（剩余5秒对照）+ 失衡连携与雷影天华终结技",
        steps: &[
            direct_step(1221002, 1, false),
            direct_step(1221006, 2, false),
            CuratedStep {
                kind: StepKind::CatalogSelfAnomaly {
                    skill_id: 20012210,
                    remaining_seconds: Some(5.0),
                },
                repetitions: 2,
                target_stunned: false,
            },
            direct_step(1221009, 1, true),
            direct_step(1221010, 1, true),
        ],
        default_groups: &["yanagi.core", "yanagi.stance.jougen"],
    },
    CuratedRotation {
        agent_id: 1261,
        id: "assault-crit",
        name: "简 · 强击暴击爆发轴",
        description: "开启狂热与啮咬：萨霍夫跳 + 掠空-横扫 + 2次可暴击强击 + 失衡连携与终幕演出终结技",
        steps: &[
            direct_step(1261002, 1, false),
            direct_step(1261004, 1, false),
            CuratedStep {
                kind: StepKind::CatalogSelfAnomaly {
                    skill_id: 20012610,
                    remaining_seconds: None,
                },
                repetitions: 2,
                target_stunned: false,
            },
            direct_step(1261009, 1, true),
            direct_step(1261010, 1, true),
        ],
        default_groups: &["jane.gnawed", "jane.frenzy"],
    },
    CuratedRotation {
        agent_id: 1401,
        id: "assault-disorder",
        name: "爱丽丝 · 强击紊乱爆发轴",
        description: "三段蓄力星芒圆舞曲 + 南十字强化特殊技 + 强击 + 物理紊乱（剩余5秒对照）+ 失衡连携与终结技",
        steps: &[
            direct_step(1401002, 1, false),
            direct_step(1401005, 1, false),
            CuratedStep {
                kind: StepKind::SyntheticAnomaly {
                    skill_id: 30014010,
                    name: "物理强击异常",
                    damage_type: DamageType::Anomaly,
                    element: Element::Physical,
                    remaining_seconds: None,
                },
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                kind: StepKind::SyntheticAnomaly {
                    skill_id: 30014011,
                    name: "物理紊乱（剩余5秒对照）",
                    damage_type: DamageType::Disorder,
                    element: Element::Physical,
                    remaining_seconds: Some(5.0),
                },
                repetitions: 1,
                target_stunned: false,
            },
            direct_step(1401009, 1, true),
            direct_step(1401010, 1, true),
        ],
        default_groups: &["alice.core.assault", "alice.core.disorder"],
    },
    CuratedRotation {
        agent_id: 1501,
        id: "ether-anomaly",
        name: "爱芮 · 妄想侵蚀爆发轴",
        description: "开启妄想重奏与妄想时刻：三段蓄力绝对音准 + 光速入坑 + 10跳侵蚀异常 + 失衡连携与终结技",
        steps: &[
            direct_step(1501002, 1, false),
            direct_step(1501005, 1, false),
            CuratedStep {
                kind: StepKind::SyntheticAnomaly {
                    skill_id: 30015010,
                    name: "以太侵蚀异常（10跳对照）",
                    damage_type: DamageType::Anomaly,
                    element: Element::Ether,
                    remaining_seconds: None,
                },
                repetitions: 10,
                target_stunned: false,
            },
            direct_step(1501008, 1, true),
            direct_step(1501009, 1, true),
        ],
        default_groups: &["aria.delusion", "aria.delusion.moment"],
    },
    CuratedRotation {
        agent_id: 1611,
        id: "sharpen-burst",
        name: "克拉蕾 · 锋御锐暴爆发轴",
        description: "开启猩红铭刻与残痕：血华誓·锻星 + 铸锋秘术 + 2次斩金断铁（含毁伤）+ 失衡连携与终结技",
        steps: &[
            direct_step(1611002, 1, false),
            direct_step(1611005, 1, false),
            direct_step(1611006, 2, false),
            direct_step(1611011, 1, true),
            direct_step(1611012, 1, true),
        ],
        default_groups: &["clare.scarlet", "clare.scars", "clare.additional.edge"],
    },
    CuratedRotation {
        agent_id: 1601,
        id: "sunbringer-ember-burst",
        name: "挽昼 · 燎源锋御烬灭轴",
        description: "开启极昼与烬痕/烬灭：执旌·聚锋 + 焚夜·长暗终焉 + 燃灯·永昼之炬 + 2次毁伤 + 失衡连携与终结技「此愿，重塑万象」",
        steps: &[
            direct_step(1601004, 1, false),
            direct_step(1601009, 1, false),
            direct_step(1601012, 1, false),
            direct_step(20016010, 2, false),
            direct_step(1601019, 1, true),
            direct_step(1601021, 1, true),
        ],
        default_groups: &[
            "sunbringer.polar_day",
            "sunbringer.ember_scar",
            "sunbringer.extra.sharp_crit",
        ],
    },
    CuratedRotation {
        agent_id: 1651,
        id: "kafka-lightning-disorder",
        name: "卡芙卡 · 掣电极性紊乱轴",
        description: "暮夜猎曲·宣叙（3 轮各接掣电）+ 未失衡失序回响及其极性紊乱 + 失衡终结技致昨日的挽歌及其极性紊乱（剩余5秒对照）",
        steps: &[
            direct_step(1651005, 2, false),
            CuratedStep {
                kind: StepKind::CatalogSelfAnomaly {
                    skill_id: 20016512,
                    remaining_seconds: Some(5.0),
                },
                repetitions: 2,
                target_stunned: false,
            },
            direct_step(1651007, 1, false),
            CuratedStep {
                kind: StepKind::CatalogSelfAnomaly {
                    skill_id: 20016512,
                    remaining_seconds: Some(5.0),
                },
                repetitions: 1,
                target_stunned: false,
            },
            direct_step(1651002, 1, false),
            CuratedStep {
                kind: StepKind::CatalogSelfAnomaly {
                    skill_id: 20016516,
                    remaining_seconds: Some(5.0),
                },
                repetitions: 1,
                target_stunned: false,
            },
            direct_step(1651013, 1, true),
            CuratedStep {
                kind: StepKind::CatalogSelfAnomaly {
                    skill_id: 20016513,
                    remaining_seconds: Some(5.0),
                },
                repetitions: 1,
                target_stunned: true,
            },
        ],
        default_groups: &[
            "kafka.core",
            "kafka.core.disorder_stun_floor",
            "kafka.extra",
        ],
    },
    CuratedRotation {
        agent_id: 1661,
        id: "robin-aftershock-support",
        name: "知更鸟 · 幕后协奏追击轴",
        description: "万籁与我同歌入幕后协奏 + 2次强化特殊技震律齐鸣 + 登场技星耀时刻 + 失衡终结技星辰协奏曲",
        steps: &[
            direct_step(1661002, 1, false),
            direct_step(22661002, 2, false),
            direct_step(1661005, 1, false),
            direct_step(1661007, 1, true),
        ],
        default_groups: &[
            "robin.core.shield_dmg",
            "robin.guardian_aria",
            "robin.core.accent_beat",
        ],
    },
];

struct CuratedTeamPreset {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    first_agent_id: u64,
    second_agent_id: u64,
    third_agent_id: u64,
    default_rotation: &'static str,
    second_groups: &'static [&'static str],
    third_groups: &'static [&'static str],
}

const CURATED_TEAM_PRESETS: &[CuratedTeamPreset] = &[
    CuratedTeamPreset {
        id: "remiel-lumen-anomaly",
        name: "蕾米埃尔 · 三异常耀变队（蕾米 + 菲欧妮 + 薇薇安）",
        description: "触发三异常异化 + 菲欧妮灼蚀 + 本人流明与火队友双虚曜样本",
        first_agent_id: 1581,
        second_agent_id: 1641,
        third_agent_id: 1331,
        default_rotation: "radiance-burst",
        second_groups: &["pheony.core.charred"],
        third_groups: &[],
    },
    CuratedTeamPreset {
        id: "fioni-velina-turbulence",
        name: "菲欧妮 · 灼蚀风化乱流队（菲欧妮 + 维琳娜 + 薇薇安）",
        description: "菲欧妮灼蚀暴击覆盖灼烧与维琳娜两层风蚀乱流，含双异常配合",
        first_agent_id: 1641,
        second_agent_id: 1561,
        third_agent_id: 1331,
        default_rotation: "charred-anomaly",
        second_groups: &["velina.core.cyclone", "velina.erosion"],
        third_groups: &[],
    },
    CuratedTeamPreset {
        id: "velina-fioni-turbulence",
        name: "维琳娜 · 乱流灼蚀支援队（维琳娜 + 菲欧妮 + 柚叶）",
        description: "维琳娜触发两层风蚀乱流并享受菲欧妮灼蚀暴击与柚叶全队增益",
        first_agent_id: 1561,
        second_agent_id: 1641,
        third_agent_id: 1411,
        default_rotation: "turbulence-support",
        second_groups: &["pheony.core.charred"],
        third_groups: &["yuzu.wish", "yuzu.fright"],
    },
    CuratedTeamPreset {
        id: "vivian-yanagi-abloom",
        name: "薇薇安 · 电异放紊乱队（薇薇安 + 月城柳 + 耀嘉音）",
        description: "薇薇安按二号位月城柳触发电异放，配耀嘉音加攻与全队增伤",
        first_agent_id: 1331,
        second_agent_id: 1221,
        third_agent_id: 1311,
        default_rotation: "abloom-release",
        second_groups: &["yanagi.core"],
        third_groups: &["astra.attack.first", "astra.aria"],
    },
    CuratedTeamPreset {
        id: "yanagi-vivian-disorder",
        name: "月城柳 · 极性紊乱穿透队（月城柳 + 薇薇安 + 丽娜）",
        description: "月城柳极性紊乱核心配薇薇安双异常与丽娜穿透率/感电增伤",
        first_agent_id: 1221,
        second_agent_id: 1331,
        third_agent_id: 1211,
        default_rotation: "polarity-disorder",
        second_groups: &[],
        third_groups: &["rina.penetration", "rina.shock"],
    },
    CuratedTeamPreset {
        id: "jane-burnice-assault",
        name: "简 · 强击暴击双异常队（简 + 柏妮思 + 柚叶）",
        description: "简狂热啮咬暴击强击配柏妮思与柚叶狸之愿/甜蜜惊吓",
        first_agent_id: 1261,
        second_agent_id: 1171,
        third_agent_id: 1411,
        default_rotation: "assault-crit",
        second_groups: &[],
        third_groups: &["yuzu.wish", "yuzu.fright"],
    },
    CuratedTeamPreset {
        id: "silver-anby-aftershock",
        name: "零号·安比 · 追击爆发队（零号·安比 + 耀嘉音 + 妮可）",
        description: "追击爆发轴配耀嘉音高额加攻增伤与妮可减防",
        first_agent_id: 1381,
        second_agent_id: 1311,
        third_agent_id: 1031,
        default_rotation: "aftershock-burst",
        second_groups: &["astra.attack.first", "astra.aria"],
        third_groups: &["nicole.defense"],
    },
    CuratedTeamPreset {
        id: "yixuan-sheer-team",
        name: "仪玄 · 命破贯穿队（仪玄 + 卢西娅 + 耀嘉音）",
        description: "贯穿双大爆发轴配卢西娅以太帷幕/破暗贯穿力转模与耀嘉音增伤",
        first_agent_id: 1371,
        second_agent_id: 1451,
        third_agent_id: 1311,
        default_rotation: "sheer-burst",
        second_groups: &["lucia.spring", "lucia.lullaby", "lucia.dark_break"],
        third_groups: &["astra.attack.first", "astra.aria"],
    },
    CuratedTeamPreset {
        id: "miyabi-frost-team",
        name: "星见雅 · 霜月蓄力队（星见雅 + 月城柳 + 苍角）",
        description: "霜月蓄力爆发轴配月城柳紊乱联动与苍角涡流展旗加攻",
        first_agent_id: 1091,
        second_agent_id: 1221,
        third_agent_id: 1131,
        default_rotation: "frost-burst",
        second_groups: &["yanagi.core"],
        third_groups: &["soukaku.flag.vortex"],
    },
    CuratedTeamPreset {
        id: "yeshunguang-verdict-team",
        name: "叶瞬光 · 决裁明心境队（叶瞬光 + 耀嘉音 + 妮可）",
        description: "明心境爆发轴配耀嘉音与妮可常规直伤支援",
        first_agent_id: 1431,
        second_agent_id: 1311,
        third_agent_id: 1031,
        default_rotation: "mingxin-burst",
        second_groups: &["astra.attack.first", "astra.aria"],
        third_groups: &["nicole.defense"],
    },
    CuratedTeamPreset {
        id: "sunbringer-robin-vanguard",
        name: "挽昼 · 燎源锋御队（挽昼 + 知更鸟 + 橘福福）",
        description: "挽昼燎源锋御烬灭爆发配知更鸟守护咏叹加防增伤与橘福福虎啸暴伤/失衡辅助",
        first_agent_id: 1601,
        second_agent_id: 1661,
        third_agent_id: 1391,
        default_rotation: "sunbringer-ember-burst",
        second_groups: &[
            "robin.core.shield_dmg",
            "robin.guardian_aria",
            "robin.core.accent_beat",
        ],
        third_groups: &["jufufu.roar"],
    },
    CuratedTeamPreset {
        id: "kafka-vivian-disorder",
        name: "卡芙卡 · 掣电双异常紊乱队（卡芙卡 + 薇薇安 + 柚叶）",
        description: "卡芙卡紊乱失衡易伤下限与掣电极性紊乱配薇薇安异放与柚叶狸之愿",
        first_agent_id: 1651,
        second_agent_id: 1331,
        third_agent_id: 1411,
        default_rotation: "kafka-lightning-disorder",
        second_groups: &[],
        third_groups: &["yuzu.wish", "yuzu.fright"],
    },
];

pub fn list_agent_presets(
    catalog: &NormalizedCatalog,
    rules: &RuleCatalog,
    agent_id: EntityId,
) -> Result<AgentPresetCatalog> {
    let agent = catalog
        .agents
        .iter()
        .find(|entry| entry.id == agent_id)
        .with_context(|| format!("目录缺少代理人 {}", agent_id.0))?;
    let owned_skills = owned_skills_by_id(rules, &agent_id);
    let mut rotations = Vec::new();
    for curated in CURATED_ROTATIONS
        .iter()
        .filter(|entry| entry.agent_id == agent_id.0)
    {
        if let Some(summary) = build_curated_summary(curated, &owned_skills) {
            rotations.push(summary);
        }
    }
    if let Some(standard) = build_standard_summary(rules, &agent_id) {
        rotations.push(standard);
    }
    let teams: Vec<TeamPresetSummary> = CURATED_TEAM_PRESETS
        .iter()
        .filter(|preset| {
            preset.first_agent_id == agent_id.0
                && catalog
                    .agents
                    .iter()
                    .any(|entry| entry.id.0 == preset.second_agent_id)
                && catalog
                    .agents
                    .iter()
                    .any(|entry| entry.id.0 == preset.third_agent_id)
        })
        .map(|preset| TeamPresetSummary {
            id: preset.id.to_owned(),
            name: preset.name.to_owned(),
            description: preset.description.to_owned(),
            rotation_id: preset.default_rotation.to_owned(),
            members: vec![
                TeamPresetMemberRef {
                    slot: AgentSlot::First,
                    agent_id: EntityId(preset.first_agent_id),
                    agent_name: catalog_agent_name(catalog, preset.first_agent_id),
                },
                TeamPresetMemberRef {
                    slot: AgentSlot::Second,
                    agent_id: EntityId(preset.second_agent_id),
                    agent_name: catalog_agent_name(catalog, preset.second_agent_id),
                },
                TeamPresetMemberRef {
                    slot: AgentSlot::Third,
                    agent_id: EntityId(preset.third_agent_id),
                    agent_name: catalog_agent_name(catalog, preset.third_agent_id),
                },
            ],
        })
        .collect();
    let mut skills: Vec<SkillSummary> = rules
        .skills
        .iter()
        .filter(|bound| bound.skill.owner == agent_id)
        .map(|bound| SkillSummary {
            id: bound.skill.id.clone(),
            name: bound.skill.name.clone(),
            damage_type: bound.skill.damage_type,
            element: bound.skill.element,
            tags: bound.skill.tags.clone(),
            total_multiplier: bound.skill.segments.iter().map(|seg| seg.multiplier).sum(),
            unlock: bound.unlock,
        })
        .collect();
    skills.sort_by_key(|skill| skill.id.0);
    Ok(AgentPresetCatalog {
        agent: agent.name.clone(),
        agent_id: agent.id.clone(),
        rotations,
        teams,
        skills,
    })
}

/// Resolve the recommended teammate IDs `(second, third)` for a given agent and `--team` key.
/// Useful for callers (e.g. CLI multi-agent import) that want to fill matching user-imported builds
/// before falling back to baseline teammate templates.
pub fn resolve_team_member_ids(
    catalog: &NormalizedCatalog,
    first_agent_id: EntityId,
    team_key: &str,
) -> Result<(EntityId, EntityId)> {
    let trimmed = team_key.trim();
    let first = catalog
        .agents
        .iter()
        .find(|entry| entry.id == first_agent_id)
        .with_context(|| format!("目录缺少代理人 {}", first_agent_id.0))?;
    let resolved = resolve_team_plan(catalog, first, trimmed)?;
    Ok((
        EntityId(resolved.second_agent_id),
        EntityId(resolved.third_agent_id),
    ))
}

pub fn build_calculation_input(
    engine: &Engine<'_>,
    request: &PresetRequest,
) -> Result<PresetOutput> {
    let agent = engine
        .catalog
        .agents
        .iter()
        .find(|entry| entry.id == request.first.agent)
        .with_context(|| format!("目录缺少代理人 {}", request.first.agent.0))?;

    let mut team = TeamInput {
        first: request.first.clone(),
        second: request.second.clone(),
        third: request.third.clone(),
        bangboo: request.bangboo.clone(),
    };
    let mut team_id = None;
    let mut team_name = None;
    let mut team_members = vec![TeamMemberSummary {
        slot: AgentSlot::First,
        agent_id: agent.id.clone(),
        agent_name: agent.name.clone(),
        source: TeamMemberSource::Provided,
    }];
    let mut planned_second_groups: Vec<&'static str> = Vec::new();
    let mut planned_third_groups: Vec<&'static str> = Vec::new();
    let mut team_default_rotation: Option<&'static str> = None;

    if let Some(team_key) = request
        .team
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        let plan = resolve_team_plan(engine.catalog, agent, team_key)?;
        team_id = Some(plan.id.clone());
        team_name = Some(plan.name.clone());
        team_default_rotation = plan.default_rotation;

        let second_source = if team.second.is_some() {
            TeamMemberSource::Provided
        } else {
            let pick = if team
                .third
                .as_ref()
                .is_some_and(|member| member.agent.0 == plan.second_agent_id)
            {
                plan.third_agent_id
            } else {
                plan.second_agent_id
            };
            team.second = Some(baseline_teammate_build(engine.catalog, pick)?);
            TeamMemberSource::BaselineTemplate
        };
        let third_source = if team.third.is_some() {
            TeamMemberSource::Provided
        } else {
            let pick = if team
                .second
                .as_ref()
                .is_some_and(|member| member.agent.0 == plan.third_agent_id)
            {
                plan.second_agent_id
            } else {
                plan.third_agent_id
            };
            team.third = Some(baseline_teammate_build(engine.catalog, pick)?);
            TeamMemberSource::BaselineTemplate
        };

        if let Some(second) = &team.second {
            team_members.push(TeamMemberSummary {
                slot: AgentSlot::Second,
                agent_id: second.agent.clone(),
                agent_name: catalog_agent_name(engine.catalog, second.agent.0),
                source: second_source,
            });
            if second.agent.0 == plan.second_agent_id {
                planned_second_groups = plan.second_groups.to_vec();
            } else if second.agent.0 == plan.third_agent_id {
                planned_second_groups = plan.third_groups.to_vec();
            }
        }
        if let Some(third) = &team.third {
            team_members.push(TeamMemberSummary {
                slot: AgentSlot::Third,
                agent_id: third.agent.clone(),
                agent_name: catalog_agent_name(engine.catalog, third.agent.0),
                source: third_source,
            });
            if third.agent.0 == plan.third_agent_id {
                planned_third_groups = plan.third_groups.to_vec();
            } else if third.agent.0 == plan.second_agent_id {
                planned_third_groups = plan.second_groups.to_vec();
            }
        }
    } else {
        if let Some(second) = &team.second {
            team_members.push(TeamMemberSummary {
                slot: AgentSlot::Second,
                agent_id: second.agent.clone(),
                agent_name: catalog_agent_name(engine.catalog, second.agent.0),
                source: TeamMemberSource::Provided,
            });
        }
        if let Some(third) = &team.third {
            team_members.push(TeamMemberSummary {
                slot: AgentSlot::Third,
                agent_id: third.agent.clone(),
                agent_name: catalog_agent_name(engine.catalog, third.agent.0),
                source: TeamMemberSource::Provided,
            });
        }
    }

    let requested_rotation = request
        .rotation
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(DEFAULT_ROTATION);
    let rotation_key = if requested_rotation == DEFAULT_ROTATION {
        team_default_rotation.unwrap_or(DEFAULT_ROTATION)
    } else {
        requested_rotation
    };

    let owned_skills = owned_skills_by_id(engine.rules, &agent.id);
    let resolved = resolve_rotation(
        engine.catalog,
        engine.rules,
        &team,
        agent,
        rotation_key,
        &owned_skills,
        request.target_stunned,
    )?;

    let mut buffs = BuffControlOverride::default();
    let mut enabled_buffs = Vec::new();
    apply_unlocked_groups(
        engine.rules,
        AgentSlot::First,
        &team.first,
        &resolved.default_groups,
        &mut buffs,
        &mut enabled_buffs,
    );
    if let Some(second) = &team.second {
        apply_unlocked_groups(
            engine.rules,
            AgentSlot::Second,
            second,
            &planned_second_groups,
            &mut buffs,
            &mut enabled_buffs,
        );
    }
    if let Some(third) = &team.third {
        apply_unlocked_groups(
            engine.rules,
            AgentSlot::Third,
            third,
            &planned_third_groups,
            &mut buffs,
            &mut enabled_buffs,
        );
    }

    let mut field_label = None;
    let mut stage_default_enemy: Option<FieldEncounterSummary> = None;
    let resolved_field = match &request.field {
        Some(FieldSpec::Preset(spec)) => {
            let resolved = resolve_field_preset_spec(
                engine.catalog,
                engine.rules,
                &spec.id,
                spec.overrides.stage.as_deref(),
                &spec.overrides,
            )?;
            for buff_query in &request.field_buffs {
                let group_id = resolve_field_buff_group(
                    engine.rules,
                    &resolved.field_id,
                    &resolved.stage_id,
                    resolved.stage_buffs,
                    buff_query,
                )?;
                if buffs.groups.insert(group_id.clone(), true).is_none() {
                    enabled_buffs.push(group_id);
                }
            }
            field_label = Some(resolved.label);
            stage_default_enemy = resolved.default_enemy;
            Some(resolved.spec)
        }
        Some(FieldSpec::Custom(custom)) => {
            ensure!(
                request.field_buffs.is_empty(),
                "自定义场地不支持 --field-buff 预设增益筛选"
            );
            field_label = Some(format!("自定义场地 · {}", custom.name));
            Some(FieldSpec::Custom(custom.clone()))
        }
        None => {
            ensure!(
                request.field_buffs.is_empty(),
                "指定 --field-buff 时须同时指定 --field 场地预设"
            );
            None
        }
    };

    let explicit_enemy = request
        .enemy
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let (enemy, enemy_label) = match explicit_enemy {
        None | Some("stage") if stage_default_enemy.is_some() => {
            let enc = stage_default_enemy.unwrap();
            (
                EnemySpec::Preset(Preset {
                    id: enc.enemy_preset_id.clone(),
                    overrides: EnemyOverrides::default(),
                }),
                format!(
                    "关卡首领 {}（Lv.{}，防御 {:.1}，{}）",
                    enc.name, enc.level, enc.defense, enc.enemy_preset_id
                ),
            )
        }
        Some("stage") => bail!("使用 --enemy stage 须同时指定包含敌人的 --field 场地阶段"),
        key => build_team_enemy(engine.catalog, &team, key.unwrap_or(DEFAULT_ENEMY))?,
    };

    let input = CalculationInput {
        team,
        enemy,
        field: resolved_field,
        buffs,
        policy: FormulaPolicy::default(),
        combo: SkillComboSpec {
            hits: resolved.hits,
        },
        custom_skills: resolved.custom_skills,
    };
    // Verify the generated preset compiles cleanly against the active engine.
    engine.compile(&input)?;

    Ok(PresetOutput {
        agent: agent.name.clone(),
        agent_id: agent.id.clone(),
        rotation_id: resolved.id,
        rotation_name: resolved.name,
        description: resolved.description,
        team_id,
        team_name,
        team_members,
        enabled_buffs,
        field_label,
        enemy_label,
        input,
    })
}

struct ResolvedTeamPlan {
    id: String,
    name: String,
    second_agent_id: u64,
    third_agent_id: u64,
    default_rotation: Option<&'static str>,
    second_groups: &'static [&'static str],
    third_groups: &'static [&'static str],
}

fn resolve_team_plan(
    catalog: &NormalizedCatalog,
    first: &AgentRecord,
    team_key: &str,
) -> Result<ResolvedTeamPlan> {
    if team_key != DEFAULT_TEAM {
        if let Some(preset) = CURATED_TEAM_PRESETS
            .iter()
            .find(|preset| preset.id == team_key)
        {
            ensure!(
                preset.first_agent_id == first.id.0,
                "配队预设 \"{team_key}\" 的 1 号位为 {}（ID {}），与当前代理人 {}（ID {}）不匹配",
                catalog_agent_name(catalog, preset.first_agent_id),
                preset.first_agent_id,
                first.name,
                first.id.0
            );
            return Ok(ResolvedTeamPlan {
                id: preset.id.to_owned(),
                name: preset.name.to_owned(),
                second_agent_id: preset.second_agent_id,
                third_agent_id: preset.third_agent_id,
                default_rotation: Some(preset.default_rotation),
                second_groups: preset.second_groups,
                third_groups: preset.third_groups,
            });
        }
        let available: Vec<&str> = CURATED_TEAM_PRESETS
            .iter()
            .filter(|preset| preset.first_agent_id == first.id.0)
            .map(|preset| preset.id)
            .collect();
        if available.is_empty() {
            bail!(
                "代理人 {} 没有专属配队预设 \"{team_key}\"，可使用 auto 自动搭配通用双支援队",
                first.name
            );
        }
        bail!(
            "代理人 {} 没有配队预设 \"{team_key}\"，可选：auto、{}",
            first.name,
            available.join("、")
        );
    }

    if let Some(preset) = CURATED_TEAM_PRESETS
        .iter()
        .find(|preset| preset.first_agent_id == first.id.0)
    {
        return Ok(ResolvedTeamPlan {
            id: preset.id.to_owned(),
            name: preset.name.to_owned(),
            second_agent_id: preset.second_agent_id,
            third_agent_id: preset.third_agent_id,
            default_rotation: Some(preset.default_rotation),
            second_groups: preset.second_groups,
            third_groups: preset.third_groups,
        });
    }

    // Generic fallback 3-agent team for any of the 62 agents without a curated team preset.
    let candidates: &[(u64, &'static [&'static str])] = match first.specialty {
        Specialty::Anomaly => &[
            (1411, &["yuzu.wish", "yuzu.fright"]),
            (1031, &["nicole.defense"]),
            (1311, &["astra.attack.first", "astra.aria"]),
        ],
        Specialty::Rupture => &[
            (1451, &["lucia.spring", "lucia.lullaby", "lucia.dark_break"]),
            (1311, &["astra.attack.first", "astra.aria"]),
            (1031, &["nicole.defense"]),
        ],
        _ => &[
            (1311, &["astra.attack.first", "astra.aria"]),
            (1031, &["nicole.defense"]),
            (1131, &["soukaku.flag.vortex"]),
        ],
    };
    let mut picked = candidates.iter().copied().filter(|(id, _)| {
        *id != first.id.0 && catalog.agents.iter().any(|entry| entry.id.0 == *id)
    });
    let (second_agent_id, second_groups) = picked.next().context("目录缺少可用的通用二号位支援")?;
    let (third_agent_id, third_groups) = picked.next().context("目录缺少可用的通用三号位支援")?;
    Ok(ResolvedTeamPlan {
        id: "generic-support-trio".to_owned(),
        name: format!(
            "{} · 通用双支援队（{} + {} + {}）",
            first.name,
            first.name,
            catalog_agent_name(catalog, second_agent_id),
            catalog_agent_name(catalog, third_agent_id)
        ),
        second_agent_id,
        third_agent_id,
        default_rotation: None,
        second_groups,
        third_groups,
    })
}

fn baseline_teammate_build(catalog: &NormalizedCatalog, agent_id: u64) -> Result<AgentBuildInput> {
    ensure!(
        catalog.agents.iter().any(|entry| entry.id.0 == agent_id),
        "目录缺少配队预设队友 {}",
        agent_id
    );
    use StatKey::*;
    let mut stats = StatSheet::default();
    stats[PreCombatHp] = 12_000.0;
    stats[PreCombatAttack] = 2_400.0;
    stats[PreCombatDefense] = 900.0;
    stats[PreCombatCritRate] = 0.50;
    stats[PreCombatCritDamage] = 1.00;
    stats[PreCombatAnomalyProficiency] = 300.0;
    stats[PreCombatAnomalyMastery] = 160.0;
    stats[PreCombatEnergyRegen] = 2.0;

    match agent_id {
        1311 => {
            // Astra Yao: caps Core F attack conversion at 3429 ATK.
            stats[PreCombatAttack] = 3_429.0;
            stats[PreCombatEnergyRegen] = 2.4;
        }
        1411 => {
            // Yuzuha: caps wish attack conversion & fright anomaly mastery scaling.
            stats[PreCombatAttack] = 3_000.0;
            stats[PreCombatAnomalyMastery] = 200.0;
            stats[PreCombatEnergyRegen] = 2.4;
        }
        1451 => {
            // Lucia: reaches high HP for dark_break sheer-force conversion.
            stats[PreCombatHp] = 24_000.0;
            stats[PreCombatAttack] = 1_500.0;
            stats[PreCombatEnergyRegen] = 2.4;
        }
        1131 => {
            // Soukaku: caps vortex flag ATK conversion at 2500 ATK.
            stats[PreCombatAttack] = 2_500.0;
        }
        1211 => {
            // Rina: high PEN% for team penetration sharing.
            stats[PreCombatAttack] = 1_800.0;
            stats[PreCombatPenetrationRate] = 0.70;
        }
        1031 => {
            // Nicole: standard support baseline.
            stats[PreCombatAttack] = 1_800.0;
            stats[PreCombatEnergyRegen] = 2.4;
        }
        1561 => {
            // Velina: caps Core ER -> dmg/AM conversion at 2.87 ER.
            stats[PreCombatAttack] = 2_400.0;
            stats[PreCombatAnomalyProficiency] = 320.0;
            stats[PreCombatAnomalyMastery] = 160.0;
            stats[PreCombatEnergyRegen] = 2.87;
        }
        1641 => {
            // Fioni: reaches 255 AM for 100% Charred anomaly crit rate.
            stats[PreCombatAttack] = 2_600.0;
            stats[PreCombatAnomalyProficiency] = 360.0;
            stats[PreCombatAnomalyMastery] = 255.0;
        }
        1331 => {
            // Vivian: high AP for Abloom.
            stats[PreCombatAttack] = 2_600.0;
            stats[PreCombatAnomalyProficiency] = 420.0;
            stats[PreCombatAnomalyMastery] = 190.0;
        }
        1221 => {
            // Yanagi: high AP/ATK anomaly sub-carry.
            stats[PreCombatAttack] = 2_800.0;
            stats[PreCombatAnomalyProficiency] = 400.0;
            stats[PreCombatAnomalyMastery] = 190.0;
        }
        1171 => {
            // Burnice: high AP off-field fire anomaly.
            stats[PreCombatAttack] = 2_600.0;
            stats[PreCombatAnomalyProficiency] = 380.0;
            stats[PreCombatAnomalyMastery] = 180.0;
        }
        _ => {}
    }

    let skill_levels = ["basic", "dodge", "assist", "special", "chain"]
        .into_iter()
        .map(|group| (group.to_owned(), 12))
        .collect();
    Ok(AgentBuildInput {
        agent: EntityId(agent_id),
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels,
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: BTreeMap::new(),
        })),
    })
}

fn slot_prefix(slot: AgentSlot) -> &'static str {
    match slot {
        AgentSlot::First => "first",
        AgentSlot::Second => "second",
        AgentSlot::Third => "third",
    }
}

fn agent_has_unlocked_group(
    rules: &RuleCatalog,
    build: &AgentBuildInput,
    group_name: &str,
) -> bool {
    rules.effects.iter().any(|bound| {
        if bound.group != group_name {
            return false;
        }
        if !matches!(&bound.source, RuleSource::Agent { id } if *id == build.agent) {
            return false;
        }
        let u = &bound.unlock;
        let t = &build.training;
        u.core_min.is_none_or(|min| t.core_level >= min)
            && u.core_max.is_none_or(|max| t.core_level <= max)
            && u.mindscape_min.is_none_or(|min| t.mindscape >= min)
            && u.mindscape_max.is_none_or(|max| t.mindscape <= max)
            && u.potential_min.is_none_or(|min| t.potential >= min)
            && u.potential_max.is_none_or(|max| t.potential <= max)
    })
}

fn apply_unlocked_groups(
    rules: &RuleCatalog,
    slot: AgentSlot,
    build: &AgentBuildInput,
    groups: &[&str],
    buffs: &mut BuffControlOverride,
    enabled_buffs: &mut Vec<String>,
) {
    let prefix = slot_prefix(slot);
    for group in groups {
        if agent_has_unlocked_group(rules, build, group) {
            let key = format!("{prefix}/{group}");
            if buffs.groups.insert(key.clone(), true).is_none() {
                enabled_buffs.push(key);
            }
        }
    }
}

fn owned_skills_by_id<'a>(
    rules: &'a RuleCatalog,
    agent_id: &EntityId,
) -> BTreeMap<EntityId, &'a SkillSpec> {
    rules
        .skills
        .iter()
        .map(|bound| &bound.skill)
        .filter(|skill| &skill.owner == agent_id)
        .map(|skill| (skill.id.clone(), skill))
        .collect()
}

fn is_self_contained_skill(skill: &SkillSpec) -> bool {
    matches!(
        skill.damage_type,
        DamageType::RegularDirect | DamageType::Sheer | DamageType::Sharpen
    ) && skill.required_anomaly_element.is_none()
        && !skill.segments.is_empty()
}

fn skill_multiplier_sum(skill: &SkillSpec) -> f64 {
    skill
        .segments
        .iter()
        .map(|segment| segment.multiplier)
        .sum()
}

fn catalog_agent_name(catalog: &NormalizedCatalog, agent_id: u64) -> String {
    catalog
        .agents
        .iter()
        .find(|entry| entry.id.0 == agent_id)
        .map(|entry| entry.name.clone())
        .unwrap_or_else(|| format!("代理人 {agent_id}"))
}

fn build_curated_summary(
    curated: &CuratedRotation,
    owned: &BTreeMap<EntityId, &SkillSpec>,
) -> Option<RotationSummary> {
    let mut hits = Vec::with_capacity(curated.steps.len());
    for step in curated.steps {
        let (skill_id, skill_name) = match step.kind {
            StepKind::CatalogDirect(id)
            | StepKind::CatalogSelfAnomaly { skill_id: id, .. }
            | StepKind::RemielRadiance(id) => {
                let skill = owned.get(&EntityId(id))?;
                (skill.id.clone(), skill.name.clone())
            }
            StepKind::VivianRelease => {
                let skill = owned.get(&EntityId(20013310))?;
                (
                    skill.id.clone(),
                    "薇薇安·异放（带队按二号位自动选元素）".to_owned(),
                )
            }
            StepKind::SyntheticAnomaly { skill_id, name, .. } => {
                (EntityId(skill_id), name.to_owned())
            }
            StepKind::ConditionalTurbulence { .. } => (
                EntityId(30015610),
                "维琳娜·乱流（队内含风+非风成员时自动触发）".to_owned(),
            ),
        };
        hits.push(RotationStepSummary {
            skill_id,
            skill_name,
            repetitions: step.repetitions,
            target_stunned: step.target_stunned,
        });
    }
    Some(RotationSummary {
        id: curated.id.to_owned(),
        name: curated.name.to_owned(),
        description: curated.description.to_owned(),
        hits,
    })
}

fn select_standard_steps(rules: &RuleCatalog, agent_id: &EntityId) -> Vec<(EntityId, u32, bool)> {
    let candidates: Vec<&SkillSpec> = rules
        .skills
        .iter()
        .map(|bound| &bound.skill)
        .filter(|skill| &skill.owner == agent_id && is_self_contained_skill(skill))
        .collect();
    let pick_best = |tag: SkillTag, used: &BTreeSet<EntityId>| -> Option<&SkillSpec> {
        candidates
            .iter()
            .copied()
            .filter(|skill| skill.tags.contains(&tag) && !used.contains(&skill.id))
            .max_by(|left, right| {
                skill_multiplier_sum(left)
                    .total_cmp(&skill_multiplier_sum(right))
                    .then_with(|| right.id.0.cmp(&left.id.0))
            })
    };

    let mut used = BTreeSet::new();
    let mut steps = Vec::new();
    for (tag, reps, stunned) in [
        (SkillTag::Basic, 2u32, false),
        (SkillTag::EnhancedSpecial, 1u32, false),
        (SkillTag::Chain, 1u32, true),
        (SkillTag::Ultimate, 1u32, true),
    ] {
        if let Some(skill) = pick_best(tag, &used) {
            used.insert(skill.id.clone());
            steps.push((skill.id.clone(), reps, stunned));
        }
    }
    if steps.is_empty()
        && let Some(best) = candidates.iter().copied().max_by(|left, right| {
            skill_multiplier_sum(left).total_cmp(&skill_multiplier_sum(right))
        })
    {
        steps.push((best.id.clone(), 1, false));
    }
    steps
}

fn build_standard_summary(rules: &RuleCatalog, agent_id: &EntityId) -> Option<RotationSummary> {
    let owned = owned_skills_by_id(rules, agent_id);
    let steps = select_standard_steps(rules, agent_id);
    if steps.is_empty() {
        return None;
    }
    let hits = steps
        .into_iter()
        .filter_map(|(id, repetitions, target_stunned)| {
            let skill = owned.get(&id)?;
            Some(RotationStepSummary {
                skill_id: id,
                skill_name: skill.name.clone(),
                repetitions,
                target_stunned,
            })
        })
        .collect();
    Some(RotationSummary {
        id: "standard".to_owned(),
        name: "通用标准循环（普攻×2 + 强化特殊技 + 失衡连携 + 失衡终结技）".to_owned(),
        description: "按目录自动选取各招式组最高倍率直伤/贯穿/锐化招式组合".to_owned(),
        hits,
    })
}

struct ResolvedRotation {
    id: String,
    name: String,
    description: String,
    hits: Vec<ComboEntry>,
    custom_skills: Vec<SkillSpec>,
    default_groups: Vec<&'static str>,
}

fn resolve_rotation(
    catalog: &NormalizedCatalog,
    rules: &RuleCatalog,
    team: &TeamInput,
    agent: &AgentRecord,
    rotation_key: &str,
    owned: &BTreeMap<EntityId, &SkillSpec>,
    stunned_override: Option<bool>,
) -> Result<ResolvedRotation> {
    let curated_available = |entry: &CuratedRotation| -> bool {
        entry.steps.iter().all(|step| match step.kind {
            StepKind::CatalogDirect(id)
            | StepKind::CatalogSelfAnomaly { skill_id: id, .. }
            | StepKind::RemielRadiance(id) => owned.contains_key(&EntityId(id)),
            StepKind::VivianRelease => owned.contains_key(&EntityId(20013310)),
            StepKind::SyntheticAnomaly { .. } | StepKind::ConditionalTurbulence { .. } => true,
        })
    };
    let curated_for_agent = |wanted: Option<&str>| -> Option<&CuratedRotation> {
        CURATED_ROTATIONS.iter().find(|entry| {
            entry.agent_id == agent.id.0
                && wanted.is_none_or(|id| entry.id == id)
                && curated_available(entry)
        })
    };

    if rotation_key == DEFAULT_ROTATION {
        if let Some(curated) = curated_for_agent(None) {
            return expand_curated_rotation(catalog, team, agent, curated, owned, stunned_override);
        }
    } else if rotation_key != "standard" {
        if let Some(curated) = curated_for_agent(Some(rotation_key)) {
            return expand_curated_rotation(catalog, team, agent, curated, owned, stunned_override);
        }
        let available: Vec<&str> = CURATED_ROTATIONS
            .iter()
            .filter(|entry| entry.agent_id == agent.id.0)
            .map(|entry| entry.id)
            .chain(std::iter::once("standard"))
            .collect();
        bail!(
            "代理人 {} 没有排轴预设 \"{rotation_key}\"，可选：auto、{}",
            agent.name,
            available.join("、")
        );
    }

    let steps = select_standard_steps(rules, &agent.id);
    ensure!(
        !steps.is_empty(),
        "代理人 {} 缺少可用的标准技能",
        agent.name
    );
    let hits = steps
        .into_iter()
        .map(
            |(skill_id, repetitions, default_stunned)| -> Result<ComboEntry> {
                let reps = NonZeroU32::new(repetitions)
                    .with_context(|| format!("排轴技能 {} 次数必须大于 0", skill_id.0))?;
                Ok(ComboEntry {
                    skill: skill_id,
                    repetitions: reps,
                    target_stunned: stunned_override.unwrap_or(default_stunned),
                    attribution: HitAttribution {
                        owner: AgentSlot::First,
                        anomaly_provider: None,
                        anomaly_trigger: None,
                    },
                    include_delayed_damage: true,
                    include_secondary_damage: true,
                    context: HitContext::default(),
                })
            },
        )
        .collect::<Result<Vec<_>>>()?;
    Ok(ResolvedRotation {
        id: "standard".to_owned(),
        name: format!("{} · 通用标准循环", agent.name),
        description: "普攻×2 + 强化特殊技 + 失衡连携 + 失衡终结技（自动取各组最高倍率技能）"
            .to_owned(),
        hits,
        custom_skills: Vec::new(),
        default_groups: Vec::new(),
    })
}

fn expand_curated_rotation(
    catalog: &NormalizedCatalog,
    team: &TeamInput,
    agent: &AgentRecord,
    curated: &CuratedRotation,
    owned: &BTreeMap<EntityId, &SkillSpec>,
    stunned_override: Option<bool>,
) -> Result<ResolvedRotation> {
    let mut hits = Vec::with_capacity(curated.steps.len());
    let mut custom_skills = Vec::new();

    for step in curated.steps {
        let reps = NonZeroU32::new(step.repetitions).context("排轴招式次数必须大于 0")?;
        let target_stunned = stunned_override.unwrap_or(step.target_stunned);
        match step.kind {
            StepKind::CatalogDirect(skill_id) => {
                hits.push(ComboEntry {
                    skill: EntityId(skill_id),
                    repetitions: reps,
                    target_stunned,
                    attribution: HitAttribution {
                        owner: AgentSlot::First,
                        anomaly_provider: None,
                        anomaly_trigger: None,
                    },
                    include_delayed_damage: true,
                    include_secondary_damage: true,
                    context: HitContext::default(),
                });
            }
            StepKind::CatalogSelfAnomaly {
                skill_id,
                remaining_seconds,
            } => {
                hits.push(ComboEntry {
                    skill: EntityId(skill_id),
                    repetitions: reps,
                    target_stunned,
                    attribution: HitAttribution {
                        owner: AgentSlot::First,
                        anomaly_provider: Some(AgentSlot::First),
                        anomaly_trigger: Some(AgentSlot::First),
                    },
                    include_delayed_damage: false,
                    include_secondary_damage: false,
                    context: HitContext {
                        remaining_seconds,
                        ..Default::default()
                    },
                });
            }
            StepKind::RemielRadiance(skill_id) => {
                let mut context = HitContext::default();
                if let Some((ally_slot, ally_element)) =
                    first_non_lumen_teammate_slot_and_element(catalog, team)
                {
                    context.radiance_samples = vec![
                        RadianceSample {
                            provider: AgentSlot::First,
                            element: Element::Lumen,
                            snapshot: None,
                        },
                        RadianceSample {
                            provider: ally_slot,
                            element: ally_element,
                            snapshot: None,
                        },
                    ];
                }
                hits.push(ComboEntry {
                    skill: EntityId(skill_id),
                    repetitions: reps,
                    target_stunned,
                    attribution: HitAttribution {
                        owner: AgentSlot::First,
                        anomaly_provider: Some(AgentSlot::First),
                        anomaly_trigger: Some(AgentSlot::First),
                    },
                    include_delayed_damage: false,
                    include_secondary_damage: false,
                    context,
                });
            }
            StepKind::VivianRelease => {
                let (skill_id, provider_slot) = select_vivian_release_skill(catalog, team, owned);
                hits.push(ComboEntry {
                    skill: skill_id,
                    repetitions: reps,
                    target_stunned,
                    attribution: HitAttribution {
                        owner: AgentSlot::First,
                        anomaly_provider: Some(provider_slot),
                        anomaly_trigger: Some(AgentSlot::First),
                    },
                    include_delayed_damage: false,
                    include_secondary_damage: false,
                    context: HitContext::default(),
                });
            }
            StepKind::SyntheticAnomaly {
                skill_id,
                name,
                damage_type,
                element,
                remaining_seconds,
            } => {
                custom_skills.push(SkillSpec {
                    id: EntityId(skill_id),
                    owner: agent.id.clone(),
                    name: name.to_owned(),
                    damage_type,
                    element,
                    tags: Vec::new(),
                    training_group: None,
                    required_anomaly_element: None,
                    segments: vec![DamageSegment::default()],
                });
                hits.push(ComboEntry {
                    skill: EntityId(skill_id),
                    repetitions: reps,
                    target_stunned,
                    attribution: HitAttribution {
                        owner: AgentSlot::First,
                        anomaly_provider: Some(AgentSlot::First),
                        anomaly_trigger: Some(AgentSlot::First),
                    },
                    include_delayed_damage: false,
                    include_secondary_damage: false,
                    context: HitContext {
                        remaining_seconds,
                        ..Default::default()
                    },
                });
            }
            StepKind::ConditionalTurbulence { remaining_seconds } => {
                if let Some((wind_slot, wind_record, provider_slot, provider_elem)) =
                    find_turbulence_pair(catalog, team)
                    && let Some((turbulence_base, compensation)) =
                        anomaly::turbulence_baseline(provider_elem)
                {
                    let custom_id = EntityId(30015610);
                    custom_skills.push(SkillSpec {
                        id: custom_id.clone(),
                        owner: wind_record.id.clone(),
                        name: format!("{}·乱流", wind_record.name),
                        damage_type: DamageType::Turbulence,
                        element: provider_elem,
                        tags: Vec::new(),
                        training_group: None,
                        required_anomaly_element: None,
                        segments: vec![DamageSegment {
                            multiplier: turbulence_base,
                            time_compensation: Some(compensation),
                            ..Default::default()
                        }],
                    });
                    hits.push(ComboEntry {
                        skill: custom_id,
                        repetitions: reps,
                        target_stunned,
                        attribution: HitAttribution {
                            owner: wind_slot,
                            anomaly_provider: Some(provider_slot),
                            anomaly_trigger: Some(wind_slot),
                        },
                        include_delayed_damage: false,
                        include_secondary_damage: false,
                        context: HitContext {
                            remaining_seconds: Some(remaining_seconds),
                            ..Default::default()
                        },
                    });
                }
            }
        }
    }

    ensure!(
        !hits.is_empty(),
        "代理人 {} 的排轴预设 \"{}\" 没有可执行的招式",
        agent.name,
        curated.id
    );
    Ok(ResolvedRotation {
        id: curated.id.to_owned(),
        name: curated.name.to_owned(),
        description: curated.description.to_owned(),
        hits,
        custom_skills,
        default_groups: curated.default_groups.to_vec(),
    })
}

fn select_vivian_release_skill(
    catalog: &NormalizedCatalog,
    team: &TeamInput,
    owned: &BTreeMap<EntityId, &SkillSpec>,
) -> (EntityId, AgentSlot) {
    for (slot, member) in [
        (AgentSlot::Second, team.second.as_ref()),
        (AgentSlot::Third, team.third.as_ref()),
    ] {
        let Some(member) = member else {
            continue;
        };
        let Some(record) = catalog.agents.iter().find(|entry| entry.id == member.agent) else {
            continue;
        };
        let mapped = match record.element.damage_bonus_and_resistance_element() {
            Element::Ether => Some(20013310),
            Element::Electric => Some(20013311),
            Element::Fire => Some(20013312),
            Element::Physical => Some(20013313),
            Element::Ice => Some(20013314),
            Element::Wind => Some(20013315),
            Element::Lumen
            | Element::Frost
            | Element::AuricInk
            | Element::HonedEdge
            | Element::GenesisFlare => None,
        };
        if let Some(id) = mapped
            && owned.contains_key(&EntityId(id))
        {
            return (EntityId(id), slot);
        }
    }
    (EntityId(20013310), AgentSlot::First)
}

fn find_turbulence_pair<'a>(
    catalog: &'a NormalizedCatalog,
    team: &TeamInput,
) -> Option<(AgentSlot, &'a AgentRecord, AgentSlot, Element)> {
    let members: Vec<(AgentSlot, &AgentRecord)> = [
        (AgentSlot::First, Some(&team.first)),
        (AgentSlot::Second, team.second.as_ref()),
        (AgentSlot::Third, team.third.as_ref()),
    ]
    .into_iter()
    .filter_map(|(slot, build)| {
        let build = build?;
        let record = catalog
            .agents
            .iter()
            .find(|entry| entry.id == build.agent)?;
        Some((slot, record))
    })
    .collect();

    let (wind_slot, wind_record) = members
        .iter()
        .copied()
        .find(|(_, record)| record.id.0 == 1561)
        .or_else(|| {
            members
                .iter()
                .copied()
                .find(|(_, record)| record.element == Element::Wind)
        })?;
    let (provider_slot, provider_record) = members.iter().copied().find(|(slot, record)| {
        *slot != wind_slot
            && record.element != Element::Wind
            && anomaly::baselines(record.element).is_some()
    })?;
    Some((
        wind_slot,
        wind_record,
        provider_slot,
        provider_record.element,
    ))
}

fn first_non_lumen_teammate_slot_and_element(
    catalog: &NormalizedCatalog,
    team: &TeamInput,
) -> Option<(AgentSlot, Element)> {
    [
        (AgentSlot::Second, team.second.as_ref()),
        (AgentSlot::Third, team.third.as_ref()),
    ]
    .into_iter()
    .filter_map(|(slot, member)| {
        let member = member?;
        let record = catalog
            .agents
            .iter()
            .find(|entry| entry.id == member.agent)?;
        Some((slot, record.element))
    })
    .find(|(_, element)| *element != Element::Lumen)
}

fn first_non_lumen_teammate_element(
    catalog: &NormalizedCatalog,
    team: &TeamInput,
) -> Option<Element> {
    first_non_lumen_teammate_slot_and_element(catalog, team).map(|(_, element)| element)
}

pub fn build_team_enemy(
    catalog: &NormalizedCatalog,
    team: &TeamInput,
    enemy_key: &str,
) -> Result<(EnemySpec, String)> {
    let agent = catalog
        .agents
        .iter()
        .find(|agent| agent.id == team.first.agent)
        .with_context(|| format!("目录缺少代理人 {}", team.first.agent.0))?;
    let element = if agent.element == Element::Lumen {
        first_non_lumen_teammate_element(catalog, team).unwrap_or(Element::Lumen)
    } else {
        agent.element
    };
    build_enemy(enemy_key, element.damage_bonus_and_resistance_element())
}

fn build_enemy(enemy_key: &str, res_element: Element) -> Result<(EnemySpec, String)> {
    let base_defense = enemy_defense(60.0, 70)?;

    let make_boss = |res_delta: f64, weak: bool| -> EnemyParameters {
        let mut damage_resistance = BTreeMap::new();
        if res_delta != 0.0 {
            damage_resistance.insert(res_element, res_delta);
        }
        EnemyParameters {
            level: 70,
            hp: 100_000_000.0,
            defense: base_defense,
            weakness: if weak { vec![res_element] } else { Vec::new() },
            damage_resistance,
            anomaly_resistance: BTreeMap::new(),
            daze_resistance: BTreeMap::new(),
            anomaly_thresholds: BTreeMap::new(),
            stun_threshold: 3000.0,
            stun_duration_seconds: 12.0,
            damage_taken: 1.0,
            direct_damage_taken: 0.0,
            indirect_damage_taken: 0.0,
            stunned_multiplier: 1.5,
            unstunned_multiplier: 1.0,
        }
    };

    match enemy_key {
        "boss-70" => Ok((
            EnemySpec::Custom(make_boss(0.0, false)),
            format!("70 级标准首领（防御 {base_defense:.1}，0% 抗性，失衡 150%）"),
        )),
        "boss-70-weak" => Ok((
            EnemySpec::Custom(make_boss(-0.2, true)),
            format!("70 级弱点首领（防御 {base_defense:.1}，-20% 抗性，失衡 150%）"),
        )),
        "boss-70-resist" => Ok((
            EnemySpec::Custom(make_boss(0.2, false)),
            format!("70 级抗性首领（防御 {base_defense:.1}，+20% 抗性，失衡 150%）"),
        )),
        preset_id => {
            let level = (!preset_id.contains('#')).then_some(70);
            Ok((
                EnemySpec::Preset(Preset {
                    id: preset_id.to_owned(),
                    overrides: EnemyOverrides {
                        level,
                        ..Default::default()
                    },
                }),
                format!("目录预设敌人 {preset_id}"),
            ))
        }
    }
}

struct ResolvedFieldPreset<'a> {
    field_id: String,
    stage_id: String,
    stage_buffs: &'a [fairy_schema::FieldBuff],
    label: String,
    default_enemy: Option<FieldEncounterSummary>,
    spec: FieldSpec,
}

/// List available Deadly Assault / Shiyu field presets, stages, primary room bosses,
/// and toggleable/selectable buff groups for CLI and WASM selectors.
pub fn list_field_presets(
    catalog: &NormalizedCatalog,
    rules: &RuleCatalog,
    filter: Option<&str>,
) -> Result<FieldPresetCatalog> {
    let structured: BTreeSet<&str> = rules
        .effects
        .iter()
        .filter_map(|bound| match &bound.source {
            RuleSource::Field { preset, .. } => Some(preset.as_str()),
            _ => None,
        })
        .collect();
    let trimmed = filter.map(str::trim).filter(|text| !text.is_empty());
    let mut matched: Vec<&FieldPreset> = match trimmed {
        None => catalog
            .field_presets
            .iter()
            .filter(|preset| structured.contains(preset.id.as_str()))
            .collect(),
        Some(query) => match query.to_ascii_lowercase().as_str() {
            "all" => catalog.field_presets.iter().collect(),
            "deadly-assault" | "deadly_assault" | "危局" | "危局强袭战" => catalog
                .field_presets
                .iter()
                .filter(|preset| {
                    preset.mode == FieldMode::DeadlyAssault
                        && structured.contains(preset.id.as_str())
                })
                .collect(),
            "shiyu" | "式舆" | "式舆防卫战" => catalog
                .field_presets
                .iter()
                .filter(|preset| {
                    preset.mode == FieldMode::Shiyu && structured.contains(preset.id.as_str())
                })
                .collect(),
            normalized => catalog
                .field_presets
                .iter()
                .filter(|preset| {
                    preset.id.to_ascii_lowercase() == normalized
                        || preset
                            .id
                            .to_ascii_lowercase()
                            .ends_with(&format!("/{normalized}"))
                        || preset.id.to_ascii_lowercase().contains(normalized)
                        || preset
                            .name
                            .as_deref()
                            .is_some_and(|name| name.contains(query))
                        || preset.stages.iter().any(|stage| {
                            stage.id.to_ascii_lowercase().contains(normalized)
                                || stage
                                    .name
                                    .as_deref()
                                    .is_some_and(|name| name.contains(query))
                                || stage.rooms.iter().any(|room| {
                                    room.monsters
                                        .iter()
                                        .any(|monster| monster.name.contains(query))
                                })
                        })
                })
                .collect(),
        },
    };
    matched.sort_by(|left, right| {
        right
            .starts_at
            .cmp(&left.starts_at)
            .then_with(|| right.id.cmp(&left.id))
    });
    let presets = matched
        .into_iter()
        .map(|preset| FieldPresetSummary {
            id: preset.id.clone(),
            mode: preset.mode,
            name: preset.name.clone(),
            starts_at: preset.starts_at.clone(),
            ends_at: preset.ends_at.clone(),
            has_structured_rules: structured.contains(preset.id.as_str()),
            stages: preset
                .stages
                .iter()
                .filter(|stage| {
                    !stage.rooms.is_empty()
                        || !stage_buff_group_summaries(rules, &preset.id, &stage.id, &stage.buffs)
                            .is_empty()
                })
                .map(|stage| FieldStageSummary {
                    id: stage.id.clone(),
                    name: stage.name.clone().filter(|name| !name.is_empty()),
                    level: stage.level,
                    default_enemy: primary_stage_encounter(&preset.id, stage),
                    buff_groups: stage_buff_group_summaries(
                        rules,
                        &preset.id,
                        &stage.id,
                        &stage.buffs,
                    ),
                })
                .collect(),
        })
        .collect();
    Ok(FieldPresetCatalog { presets })
}

fn field_mode_label(mode: FieldMode) -> &'static str {
    match mode {
        FieldMode::DeadlyAssault => "危局强袭战",
        FieldMode::Shiyu => "式舆防卫战",
        FieldMode::SimulatedBattle => "拟真激战",
    }
}

pub fn stage_enemy_preset_id(
    field_id: &str,
    stage_id: &str,
    room_id: &str,
    variant_id: &EntityId,
) -> String {
    format!("{field_id}#{stage_id}#{room_id}#{}", variant_id.0)
}

fn primary_stage_encounter(field_id: &str, stage: &FieldStage) -> Option<FieldEncounterSummary> {
    stage
        .rooms
        .iter()
        .flat_map(|room| {
            room.monsters
                .iter()
                .map(move |monster| (room.id.as_str(), monster))
        })
        .max_by(|(_, left), (_, right)| left.hp.total_cmp(&right.hp))
        .map(|(room_id, monster)| FieldEncounterSummary {
            enemy_preset_id: stage_enemy_preset_id(
                field_id,
                &stage.id,
                room_id,
                &monster.variant_id,
            ),
            name: monster.name.clone(),
            level: monster.level,
            hp: monster.hp,
            defense: monster.defense,
            weakness: monster.weakness.clone(),
        })
}

fn stage_buff_group_summaries(
    rules: &RuleCatalog,
    field_id: &str,
    stage_id: &str,
    stage_buffs: &[fairy_schema::FieldBuff],
) -> Vec<FieldBuffGroupSummary> {
    let mut by_group: BTreeMap<String, (String, bool, bool)> = BTreeMap::new();
    for bound in &rules.effects {
        let RuleSource::Field { preset, stage } = &bound.source else {
            continue;
        };
        if preset != field_id || stage.as_deref().is_some_and(|s| s != stage_id) {
            continue;
        }
        let is_info = matches!(
            bound.effect.payload,
            fairy_schema::EffectPayload::Informational
        );
        let entry = by_group
            .entry(bound.group.clone())
            .or_insert_with(|| (bound.label.clone(), bound.defaults.enabled, !is_info));
        entry.1 |= bound.defaults.enabled;
        entry.2 |= !is_info;
    }
    by_group
        .into_iter()
        .filter(|(_, (_, _, actionable))| *actionable)
        .map(|(group, (label, default_enabled, _))| {
            let matched_buff = stage_buffs.iter().find(|buff| {
                group.ends_with(&format!(".{}", buff.id))
                    || group.contains(&format!(".{}.", buff.id))
            });
            let short_id = if let Some((_, tail)) = group.rsplit_once(".selectable.") {
                tail.to_owned()
            } else if let Some(buff) = matched_buff {
                if let Some((_, suffix)) = group.rsplit_once(&format!(".{}.", buff.id)) {
                    format!("{}.{suffix}", buff.id)
                } else {
                    buff.id.clone()
                }
            } else {
                group.rsplit('.').next().unwrap_or(&group).to_owned()
            };
            let selectable = group.contains(".selectable.")
                || matched_buff.is_some_and(|buff| {
                    matches!(buff.availability, FieldBuffAvailability::Selectable)
                });
            let has_sub_group =
                matched_buff.is_some_and(|buff| group.contains(&format!(".{}.", buff.id)));
            let name = if has_sub_group {
                label.clone()
            } else {
                matched_buff
                    .map(|buff| buff.effect.name.as_str())
                    .filter(|name| !name.is_empty() && !name.ends_with("_Title"))
                    .unwrap_or(&label)
                    .to_owned()
            };
            FieldBuffGroupSummary {
                group_id: format!("field/{group}"),
                short_id,
                name,
                label,
                selectable,
                default_enabled,
            }
        })
        .collect()
}

fn resolve_field_preset_spec<'a>(
    catalog: &'a NormalizedCatalog,
    rules: &RuleCatalog,
    field_query: &str,
    stage_query: Option<&str>,
    overrides: &FieldOverrides,
) -> Result<ResolvedFieldPreset<'a>> {
    let trimmed = field_query.trim();
    let preset = catalog
        .field_presets
        .iter()
        .find(|entry| entry.id == trimmed)
        .or_else(|| {
            let matches: Vec<&FieldPreset> = catalog
                .field_presets
                .iter()
                .filter(|entry| entry.id.ends_with(&format!("/{trimmed}")))
                .collect();
            (matches.len() == 1).then_some(matches[0])
        })
        .with_context(|| {
            format!("找不到场地预设 \"{trimmed}\"（可用 `preset --list-fields` 查看期数 ID）")
        })?;

    let stage = if let Some(sq) = stage_query.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(exact) = preset.stages.iter().find(|stage| stage.id == sq) {
            exact
        } else {
            let suffix: Vec<&FieldStage> = preset
                .stages
                .iter()
                .filter(|stage| stage.id.ends_with(&format!("/{sq}")))
                .collect();
            if suffix.len() == 1 {
                suffix[0]
            } else {
                let by_name: Vec<&FieldStage> = preset
                    .stages
                    .iter()
                    .filter(|stage| {
                        stage.name.as_deref() == Some(sq)
                            || stage
                                .rooms
                                .iter()
                                .any(|room| room.monsters.iter().any(|monster| monster.name == sq))
                    })
                    .collect();
                let by_substring: Vec<&FieldStage> = if by_name.len() == 1 {
                    Vec::new()
                } else {
                    preset
                        .stages
                        .iter()
                        .filter(|stage| {
                            stage.name.as_deref().is_some_and(|name| name.contains(sq))
                                || stage.rooms.iter().any(|room| {
                                    room.monsters
                                        .iter()
                                        .any(|monster| monster.name.contains(sq))
                                })
                        })
                        .collect()
                };
                if by_name.len() == 1 {
                    by_name[0]
                } else if by_substring.len() == 1 {
                    by_substring[0]
                } else {
                    let available: Vec<String> = preset
                        .stages
                        .iter()
                        .filter(|stage| !stage.rooms.is_empty())
                        .map(
                            |stage| match stage.name.as_deref().filter(|n| !n.is_empty()) {
                                Some(name) => format!("{}（{name}）", stage.id),
                                None => stage.id.clone(),
                            },
                        )
                        .collect();
                    bail!(
                        "场地 {} 中未找到唯一阶段 \"{sq}\"，可选：{}",
                        preset.id,
                        available.join("、")
                    );
                }
            }
        }
    } else {
        preset
            .stages
            .iter()
            .find(|stage| {
                !stage.rooms.is_empty()
                    && !stage_buff_group_summaries(rules, &preset.id, &stage.id, &stage.buffs)
                        .is_empty()
            })
            .or_else(|| preset.stages.iter().find(|stage| !stage.rooms.is_empty()))
            .or_else(|| preset.stages.first())
            .with_context(|| format!("场地预设 {} 不含任何阶段", preset.id))?
    };

    let stage_name = stage
        .name
        .as_deref()
        .filter(|name| !name.is_empty())
        .map(|name| format!("{name}（{}）", stage.id))
        .unwrap_or_else(|| stage.id.clone());
    let label = format!(
        "{} {} · {stage_name}",
        field_mode_label(preset.mode),
        preset.source_id.0
    );
    let mut resolved_overrides = overrides.clone();
    resolved_overrides.stage = Some(stage.id.clone());
    Ok(ResolvedFieldPreset {
        field_id: preset.id.clone(),
        stage_id: stage.id.clone(),
        stage_buffs: &stage.buffs,
        label,
        default_enemy: primary_stage_encounter(&preset.id, stage),
        spec: FieldSpec::Preset(Preset {
            id: preset.id.clone(),
            overrides: resolved_overrides,
        }),
    })
}

fn resolve_field_buff_group(
    rules: &RuleCatalog,
    field_id: &str,
    stage_id: &str,
    stage_buffs: &[fairy_schema::FieldBuff],
    buff_query: &str,
) -> Result<String> {
    let trimmed = buff_query.trim();
    ensure!(!trimmed.is_empty(), "--field-buff 不能为空");
    let groups = stage_buff_group_summaries(rules, field_id, stage_id, stage_buffs);
    ensure!(
        !groups.is_empty(),
        "场地 {field_id} 阶段 {stage_id} 暂无已绑定的结构化增益规则"
    );

    let find_unique = |predicate: &dyn Fn(&FieldBuffGroupSummary) -> bool| -> Option<String> {
        let matched: Vec<&FieldBuffGroupSummary> = groups.iter().filter(|g| predicate(g)).collect();
        (matched.len() == 1).then(|| matched[0].group_id.clone())
    };

    if let Some(found) = find_unique(&|g| {
        g.group_id == trimmed || g.group_id.strip_prefix("field/") == Some(trimmed)
    }) {
        return Ok(found);
    }
    if let Some(found) =
        find_unique(&|g| g.short_id == trimmed || g.group_id.ends_with(&format!(".{trimmed}")))
    {
        return Ok(found);
    }
    if let Some(found) = find_unique(&|g| g.name == trimmed || g.label == trimmed) {
        return Ok(found);
    }
    if let Some(found) = find_unique(&|g| g.name.contains(trimmed) || g.label.contains(trimmed)) {
        return Ok(found);
    }

    let available: Vec<String> = groups
        .iter()
        .map(|g| format!("{}（{}）", g.short_id, g.name))
        .collect();
    bail!(
        "场地 {field_id} 阶段 {stage_id} 中未找到唯一增益 \"{trimmed}\"，可选：{}",
        available.join("、")
    )
}
