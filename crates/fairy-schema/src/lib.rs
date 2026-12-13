//! Serializable, I/O-free simulation and catalog contracts.

mod bundle;
mod catalog;
mod combat;
mod effects;
mod input;
mod stats;

pub use bundle::*;
pub use catalog::*;
pub use combat::*;
pub use effects::*;
pub use input::*;
pub use stats::*;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Element {
    Physical,
    Fire,
    Ice,
    Electric,
    Ether,
    Frost,
    AuricInk,
    Wind,
    Lumen,
    HonedEdge,
    GenesisFlare,
}

impl Element {
    /// Base element for damage bonus reception and ordinary resistance lookup.
    pub const fn damage_bonus_and_resistance_element(self) -> Self {
        match self {
            Self::Frost => Self::Ice,
            Self::AuricInk => Self::Ether,
            Self::HonedEdge => Self::Physical,
            Self::GenesisFlare => Self::Fire,
            element => element,
        }
    }

    /// Lumen can use the equivalent element of the next eligible ally for resistance.
    pub const fn resistance_element(self, lumen_equivalent: Option<Self>) -> Option<Self> {
        match (self, lumen_equivalent) {
            (Self::Lumen, None | Some(Self::Lumen)) => None,
            (Self::Lumen, Some(element)) => Some(element.damage_bonus_and_resistance_element()),
            (element, _) => Some(element.damage_bonus_and_resistance_element()),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Specialty {
    Attack,
    Stun,
    Anomaly,
    Support,
    Defense,
    Rupture,
    Vanguard,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageType {
    RegularDirect,
    Sheer,
    Sharpen,
    Anomaly,
    Disorder,
    PolarityDisorder,
    AnomalyRelease,
    Turbulence,
    Radiance,
    TrueDamage,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillTag {
    Basic,
    DodgeCounter,
    Dash,
    QuickAssist,
    DefensiveAssist,
    EvasiveAssist,
    AssistFollowUp,
    Special,
    EnhancedSpecial,
    Chain,
    Ultimate,
    FollowUp,
    Aftershock,
    Charged,
    Summon,
    Delayed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceLevel {
    VerifiedInGame,
    Consensus,
    NeedsVerify,
    Provisional,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSlot {
    First,
    Second,
    Third,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct EntityId(pub u64);
