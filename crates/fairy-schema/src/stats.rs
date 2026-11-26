use serde::{Deserialize, Serialize};
use serde_big_array::BigArray;
use std::ops::{Index, IndexMut};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatStage {
    PreCombat,
    CombatDirect,
}

macro_rules! stat_keys {
    ($($pre_combat:ident => $combat:ident),+ $(,)?) => {
        #[repr(usize)]
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
        #[serde(rename_all = "snake_case")]
        pub enum StatKey { $($pre_combat, $combat),+ }

        impl StatKey {
            pub const ALL: &'static [Self] = &[$(Self::$pre_combat, Self::$combat),+];
            pub const COUNT: usize = Self::ALL.len();

            pub const fn stage(self) -> StatStage {
                match self {
                    $(Self::$pre_combat => StatStage::PreCombat, Self::$combat => StatStage::CombatDirect),+
                }
            }

            pub const fn panel_key(self) -> Self {
                match self {
                    $(Self::$pre_combat | Self::$combat => Self::$pre_combat),+
                }
            }
        }
    };
}

stat_keys!(
    PreCombatHp => CombatDirectHp,
    PreCombatHpPercent => CombatDirectHpPercent,
    PreCombatAttack => CombatDirectAttack,
    PreCombatAttackPercent => CombatDirectAttackPercent,
    PreCombatDefense => CombatDirectDefense,
    PreCombatDefensePercent => CombatDirectDefensePercent,
    PreCombatImpact => CombatDirectImpact,
    PreCombatImpactPercent => CombatDirectImpactPercent,
    PreCombatCritRate => CombatDirectCritRate,
    PreCombatCritDamage => CombatDirectCritDamage,
    PreCombatPenetration => CombatDirectPenetration,
    PreCombatPenetrationRate => CombatDirectPenetrationRate,
    PreCombatDefenseReduction => CombatDirectDefenseReduction,
    PreCombatDefenseIgnore => CombatDirectDefenseIgnore,
    PreCombatResistancePenetration => CombatDirectResistancePenetration,
    PreCombatDamageBonus => CombatDirectDamageBonus,
    PreCombatPhysicalDamageBonus => CombatDirectPhysicalDamageBonus,
    PreCombatFireDamageBonus => CombatDirectFireDamageBonus,
    PreCombatIceDamageBonus => CombatDirectIceDamageBonus,
    PreCombatElectricDamageBonus => CombatDirectElectricDamageBonus,
    PreCombatEtherDamageBonus => CombatDirectEtherDamageBonus,
    PreCombatWindDamageBonus => CombatDirectWindDamageBonus,
    PreCombatLumenDamageBonus => CombatDirectLumenDamageBonus,
    PreCombatVulnerability => CombatDirectVulnerability,
    PreCombatDirectVulnerability => CombatDirectDirectVulnerability,
    PreCombatIndirectVulnerability => CombatDirectIndirectVulnerability,
    PreCombatDamageReduction => CombatDirectDamageReduction,
    PreCombatDirectDamageReduction => CombatDirectDirectDamageReduction,
    PreCombatIndirectDamageReduction => CombatDirectIndirectDamageReduction,
    PreCombatGlobalStunVulnerability => CombatDirectGlobalStunVulnerability,
    PreCombatStunnedVulnerability => CombatDirectStunnedVulnerability,
    PreCombatSheerForce => CombatDirectSheerForce,
    PreCombatSheerForcePercent => CombatDirectSheerForcePercent,
    PreCombatSheerDamageBonus => CombatDirectSheerDamageBonus,
    PreCombatDamagePenalty => CombatDirectDamagePenalty,
    PreCombatImbueDamageBonus => CombatDirectImbueDamageBonus,
    PreCombatSharpenDamageBonus => CombatDirectSharpenDamageBonus,
    PreCombatSharpCritDamage => CombatDirectSharpCritDamage,
    PreCombatAnomalyProficiency => CombatDirectAnomalyProficiency,
    PreCombatAnomalyProficiencyPercent => CombatDirectAnomalyProficiencyPercent,
    PreCombatAnomalyMastery => CombatDirectAnomalyMastery,
    PreCombatAnomalyMasteryPercent => CombatDirectAnomalyMasteryPercent,
    PreCombatEnergyRegen => CombatDirectEnergyRegen,
    PreCombatEnergyRegenPercent => CombatDirectEnergyRegenPercent,
    PreCombatDazeBonus => CombatDirectDazeBonus,
    PreCombatDazeVulnerability => CombatDirectDazeVulnerability,
    PreCombatAnomalyBuildup => CombatDirectAnomalyBuildup,
    PreCombatAnomalyBuildupRate => CombatDirectAnomalyBuildupRate,
    PreCombatAnomalyDuration => CombatDirectAnomalyDuration,
    PreCombatDirectMultiplier => CombatDirectDirectMultiplier,
    PreCombatDirectMultiplierCorrection => CombatDirectDirectMultiplierCorrection,
    PreCombatFinalizationMultiplier => CombatDirectFinalizationMultiplier,
    PreCombatAnomalyMultiplier => CombatDirectAnomalyMultiplier,
    PreCombatAnomalyMultiplierCorrection => CombatDirectAnomalyMultiplierCorrection,
    PreCombatAnomalyDamageBonus => CombatDirectAnomalyDamageBonus,
    PreCombatAnomalyCritRate => CombatDirectAnomalyCritRate,
    PreCombatAnomalyCritDamage => CombatDirectAnomalyCritDamage,
    PreCombatDisorderMultiplier => CombatDirectDisorderMultiplier,
    PreCombatDisorderCompensation => CombatDirectDisorderCompensation,
    PreCombatDisorderMultiplierCorrection => CombatDirectDisorderMultiplierCorrection,
    PreCombatDisorderDamageBonus => CombatDirectDisorderDamageBonus,
    PreCombatDisorderCritRate => CombatDirectDisorderCritRate,
    PreCombatDisorderCritDamage => CombatDirectDisorderCritDamage,
    PreCombatPolarityMultiplier => CombatDirectPolarityMultiplier,
    PreCombatPolarityMultiplierCorrection => CombatDirectPolarityMultiplierCorrection,
    PreCombatAnomalyReleaseMultiplier => CombatDirectAnomalyReleaseMultiplier,
    PreCombatAnomalyReleaseMultiplierCorrection => CombatDirectAnomalyReleaseMultiplierCorrection,
    PreCombatAnomalyReleaseDamageBonus => CombatDirectAnomalyReleaseDamageBonus,
    PreCombatAnomalyReleaseCritRate => CombatDirectAnomalyReleaseCritRate,
    PreCombatAnomalyReleaseCritDamage => CombatDirectAnomalyReleaseCritDamage,
    PreCombatTurbulenceMultiplier => CombatDirectTurbulenceMultiplier,
    PreCombatTurbulenceCompensation => CombatDirectTurbulenceCompensation,
    PreCombatTurbulenceMultiplierCorrection => CombatDirectTurbulenceMultiplierCorrection,
    PreCombatTurbulenceDamageBonus => CombatDirectTurbulenceDamageBonus,
    PreCombatTurbulenceCritRate => CombatDirectTurbulenceCritRate,
    PreCombatTurbulenceCritDamage => CombatDirectTurbulenceCritDamage,
    PreCombatRadianceMultiplier => CombatDirectRadianceMultiplier,
    PreCombatRadianceMultiplierCorrection => CombatDirectRadianceMultiplierCorrection,
    PreCombatRadianceDamageBonus => CombatDirectRadianceDamageBonus,
    PreCombatRadianceCritRate => CombatDirectRadianceCritRate,
    PreCombatRadianceCritDamage => CombatDirectRadianceCritDamage,
    PreCombatAlterationCoefficient => CombatDirectAlterationCoefficient,
    PreCombatSpecialMultiplier => CombatDirectSpecialMultiplier,
    PreCombatSpecialMultiplierCorrection => CombatDirectSpecialMultiplierCorrection,
    PreCombatResistanceReduction => CombatDirectResistanceReduction,
    PreCombatAlterationCoefficientCorrection => CombatDirectAlterationCoefficientCorrection,
    PreCombatAnomalyBuildupResistanceReduction => CombatDirectAnomalyBuildupResistanceReduction,
    PreCombatDamageResistance => CombatDirectDamageResistance,
    PreCombatDazeResistance => CombatDirectDazeResistance,
    PreCombatAnomalyBuildupResistance => CombatDirectAnomalyBuildupResistance,
    PreCombatStunRecoveryRate => CombatDirectStunRecoveryRate,
    PreCombatStunThreshold => CombatDirectStunThreshold,
    PreCombatRadianceResistancePenetration => CombatDirectRadianceResistancePenetration,
);

/// Dense working storage. Serialized positional order follows `StatKey::ALL`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct StatSheet(#[serde(with = "BigArray")] pub [f64; StatKey::COUNT]);

impl Default for StatSheet {
    fn default() -> Self {
        Self([0.0; StatKey::COUNT])
    }
}

pub(crate) fn deserialize_input_sheet<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<StatSheet, D::Error> {
    use std::collections::BTreeMap;
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Input {
        Dense(Box<StatSheet>),
        Named(BTreeMap<StatKey, f64>),
    }
    Ok(match Input::deserialize(deserializer)? {
        Input::Dense(sheet) => *sheet,
        Input::Named(values) => {
            let mut sheet = StatSheet::default();
            for (key, value) in values {
                sheet[key] = value;
            }
            sheet
        }
    })
}

impl Index<StatKey> for StatSheet {
    type Output = f64;

    fn index(&self, key: StatKey) -> &Self::Output {
        &self.0[key as usize]
    }
}

impl IndexMut<StatKey> for StatSheet {
    fn index_mut(&mut self, key: StatKey) -> &mut Self::Output {
        &mut self.0[key as usize]
    }
}
