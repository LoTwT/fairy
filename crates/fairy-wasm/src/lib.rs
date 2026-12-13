//! JSON bindings for evaluating an offline runtime bundle.

use std::collections::BTreeSet;
use std::fmt::Display;

use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, TracePath},
};
use fairy_schema::{
    BuffControlOverride, CalculationInput, Condition, Element, EnemySpec, EntityId, RuntimeBundle,
    RuntimeBundleError, Specialty,
};
use fairy_solver::{analysis, import::import_external_json_with_engine, optimizer, preset};
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen::prelude::*;

#[derive(Debug, Serialize)]
struct CatalogIndex<'a> {
    schema_version: u32,
    game_version: &'a str,
    snapshot_sha256: &'a str,
    agents: Vec<AgentIndexItem<'a>>,
    w_engines: Vec<WEngineIndexItem<'a>>,
    drive_discs: Vec<DriveDiscIndexItem<'a>>,
    bangboos: Vec<BangbooIndexItem<'a>>,
    boss_presets: Vec<BossPresetIndexItem<'a>>,
    hit_state_tags: Vec<&'a str>,
}

#[derive(Debug, Serialize)]
struct AgentIndexItem<'a> {
    id: &'a EntityId,
    name: &'a str,
    element: Element,
    specialty: Specialty,
    faction: &'a str,
    rarity: u8,
    max_potential: u8,
}

#[derive(Debug, Serialize)]
struct WEngineIndexItem<'a> {
    id: &'a EntityId,
    name: &'a str,
    specialty: Specialty,
    rarity: u8,
}

#[derive(Debug, Serialize)]
struct DriveDiscIndexItem<'a> {
    id: &'a EntityId,
    name: &'a str,
}

#[derive(Debug, Serialize)]
struct BangbooIndexItem<'a> {
    id: &'a EntityId,
    name: &'a str,
    rarity: u8,
}

#[derive(Debug, Serialize)]
struct BossPresetIndexItem<'a> {
    id: &'a EntityId,
    name: &'a str,
    field_id: &'a str,
    encounters: Vec<BossEncounterIndexItem<'a>>,
}

#[derive(Debug, Serialize)]
struct BossEncounterIndexItem<'a> {
    enemy_preset_id: String,
    stage_id: &'a str,
    room: &'a str,
    name: &'a str,
    level: u16,
    hp: f64,
    defense: f64,
    stun_threshold: f64,
    weakness: &'a [Element],
    resistant: &'a [Element],
}

#[derive(Serialize)]
struct WorkbenchEvaluation {
    enemy: EnemySpec,
    buffs: BuffControlOverride,
    trace: TracePath,
}

#[wasm_bindgen]
pub struct FairyEngine {
    bundle: RuntimeBundle,
    registry: CustomRuleRegistry,
}

#[wasm_bindgen]
impl FairyEngine {
    pub fn from_bundle_json(bundle_json: &str) -> Result<FairyEngine, JsValue> {
        Self::from_bundle_json_rust(bundle_json).map_err(to_js_error)
    }

    pub fn from_bundle_bytes(bytes: &[u8]) -> Result<FairyEngine, JsValue> {
        Self::from_bundle_bytes_rust(bytes).map_err(to_js_error)
    }

    pub fn version(&self) -> String {
        self.bundle.game_version.clone()
    }

    pub fn summary_json(&self) -> Result<String, JsValue> {
        self.summary_json_rust().map_err(to_js_error)
    }

    pub fn catalog_index_json(&self) -> Result<String, JsValue> {
        self.catalog_index_json_rust().map_err(to_js_error)
    }

    pub fn evaluate_workbench(
        &self,
        input_json: &str,
        boss: Option<String>,
    ) -> Result<String, JsValue> {
        self.evaluate_workbench_rust(input_json, boss.as_deref())
            .map_err(to_js_error)
    }

    pub fn evaluate_combo(&self, input_json: &str) -> Result<String, JsValue> {
        self.evaluate_combo_rust(input_json).map_err(to_js_error)
    }

    pub fn evaluate_toggle_diff(
        &self,
        input_json: &str,
        entry_id: &str,
    ) -> Result<String, JsValue> {
        self.evaluate_toggle_diff_rust(input_json, entry_id)
            .map_err(to_js_error)
    }

    pub fn evaluate_group_toggle_diff(
        &self,
        input_json: &str,
        group_id: &str,
    ) -> Result<String, JsValue> {
        self.evaluate_group_toggle_diff_rust(input_json, group_id)
            .map_err(to_js_error)
    }

    pub fn analyze(&self, request_json: &str) -> Result<String, JsValue> {
        self.analyze_rust(request_json).map_err(to_js_error)
    }

    pub fn optimize(&self, request_json: &str) -> Result<String, JsValue> {
        self.optimize_rust(request_json).map_err(to_js_error)
    }

    pub fn import_json(&self, payload_json: &str, format: &str) -> Result<String, JsValue> {
        self.import_json_rust(payload_json, format)
            .map_err(to_js_error)
    }

    pub fn build_preset_input(&self, request_json: &str) -> Result<String, JsValue> {
        self.build_preset_input_rust(request_json)
            .map_err(to_js_error)
    }

    pub fn list_agent_presets(&self, agent_id: u64) -> Result<String, JsValue> {
        self.list_agent_presets_rust(agent_id).map_err(to_js_error)
    }

    pub fn list_field_presets(&self, filter: Option<String>) -> Result<String, JsValue> {
        self.list_field_presets_rust(filter.as_deref())
            .map_err(to_js_error)
    }
}

impl FairyEngine {
    pub fn from_bundle_json_rust(bundle_json: &str) -> Result<Self, RuntimeBundleError> {
        Ok(Self {
            bundle: RuntimeBundle::from_json(bundle_json)?,
            registry: CustomRuleRegistry::standard(),
        })
    }

    pub fn from_bundle_bytes_rust(bytes: &[u8]) -> Result<Self, RuntimeBundleError> {
        Ok(Self {
            bundle: RuntimeBundle::from_json_slice(bytes)?,
            registry: CustomRuleRegistry::standard(),
        })
    }

    pub fn summary_json_rust(&self) -> Result<String, serde_json::Error> {
        let bundle = &self.bundle;
        serde_json::to_string(&serde_json::json!({
            "schema_version": bundle.schema_version,
            "game_version": bundle.game_version,
            "snapshot_sha256": bundle.snapshot_sha256,
            "agents": bundle.catalog.agents.len(),
            "w_engines": bundle.catalog.w_engines.len(),
            "drive_discs": bundle.catalog.drive_discs.len(),
            "bangboos": bundle.catalog.bangboos.len(),
            "monsters": bundle.catalog.monsters.len(),
            "boss_presets": bundle.catalog.boss_presets.len(),
            "field_presets": bundle.catalog.field_presets.len(),
            "effects": bundle.rules.effects.len(),
            "skills": bundle.rules.skills.len(),
        }))
    }

    pub fn catalog_index_json_rust(&self) -> Result<String, serde_json::Error> {
        let bundle = &self.bundle;
        let catalog = &bundle.catalog;
        let index = CatalogIndex {
            schema_version: bundle.schema_version,
            game_version: &bundle.game_version,
            snapshot_sha256: &bundle.snapshot_sha256,
            agents: catalog
                .agents
                .iter()
                .map(|agent| AgentIndexItem {
                    id: &agent.id,
                    name: &agent.name,
                    element: agent.element,
                    specialty: agent.specialty,
                    faction: &agent.faction,
                    rarity: agent.rarity,
                    max_potential: agent.potentials.len().min(usize::from(u8::MAX)) as u8,
                })
                .collect(),
            w_engines: catalog
                .w_engines
                .iter()
                .map(|engine| WEngineIndexItem {
                    id: &engine.id,
                    name: &engine.name,
                    specialty: engine.specialty,
                    rarity: engine.rarity,
                })
                .collect(),
            drive_discs: catalog
                .drive_discs
                .iter()
                .map(|disc| DriveDiscIndexItem {
                    id: &disc.id,
                    name: &disc.name,
                })
                .collect(),
            bangboos: catalog
                .bangboos
                .iter()
                .map(|bangboo| BangbooIndexItem {
                    id: &bangboo.id,
                    name: &bangboo.name,
                    rarity: bangboo.rarity,
                })
                .collect(),
            boss_presets: catalog
                .boss_presets
                .iter()
                .map(|boss| BossPresetIndexItem {
                    id: &boss.id,
                    name: &boss.name,
                    field_id: &boss.field_id,
                    encounters: boss
                        .encounters
                        .iter()
                        .map(|enc| BossEncounterIndexItem {
                            enemy_preset_id: preset::stage_enemy_preset_id(
                                &boss.field_id,
                                &enc.stage_id,
                                &enc.room,
                                &enc.monster.variant_id,
                            ),
                            stage_id: &enc.stage_id,
                            room: &enc.room,
                            name: &enc.monster.name,
                            level: enc.monster.level,
                            hp: enc.monster.hp,
                            defense: enc.monster.defense,
                            stun_threshold: enc.monster.stun_threshold,
                            weakness: &enc.monster.weakness,
                            resistant: &enc.monster.resistant,
                        })
                        .collect(),
                })
                .collect(),
            hit_state_tags: {
                let mut tags = BTreeSet::new();
                for bound in &bundle.rules.effects {
                    collect_hit_state_tags(&bound.effect.condition, &mut tags);
                }
                tags.into_iter().collect()
            },
        };
        serde_json::to_string(&index)
    }

    /// Reconcile editable controls after a source change without weakening strict JSON evaluation.
    pub fn evaluate_workbench_rust(
        &self,
        input_json: &str,
        boss: Option<&str>,
    ) -> Result<String, String> {
        let mut input: CalculationInput = serde_json::from_str(input_json)
            .map_err(|error| format!("输入 JSON 解析失败：{error}"))?;
        let catalog = &self.bundle.catalog;
        if let Some(key) = boss {
            input.enemy = preset::build_team_enemy(catalog, &input.team, key)
                .map_err(|error| format!("{error:#}"))?
                .0;
        }
        let engine = Engine {
            catalog,
            rules: &self.bundle.rules,
            registry: &self.registry,
        };
        let trace = engine
            .evaluate_after_source_change(&mut input)
            .map_err(|error| format!("{error:#}"))?;
        serde_json::to_string(&WorkbenchEvaluation {
            enemy: input.enemy,
            buffs: input.buffs,
            trace,
        })
        .map_err(|error| format!("结果 JSON 序列化失败：{error}"))
    }

    pub fn evaluate_combo_rust(&self, input_json: &str) -> Result<String, String> {
        self.evaluate_json(input_json, |engine, input| engine.evaluate_combo(input))
    }

    pub fn evaluate_toggle_diff_rust(
        &self,
        input_json: &str,
        entry_id: &str,
    ) -> Result<String, String> {
        self.evaluate_json(input_json, |engine, input| {
            engine.evaluate_entry_toggle_delta(input, entry_id)
        })
    }

    pub fn evaluate_group_toggle_diff_rust(
        &self,
        input_json: &str,
        group_id: &str,
    ) -> Result<String, String> {
        self.evaluate_json(input_json, |engine, input| {
            engine.evaluate_group_toggle_delta(input, group_id)
        })
    }

    pub fn analyze_rust(&self, request_json: &str) -> Result<String, String> {
        self.evaluate_json(request_json, analysis::analyze)
    }

    pub fn optimize_rust(&self, request_json: &str) -> Result<String, String> {
        self.evaluate_json(request_json, optimizer::optimize)
    }

    pub fn import_json_rust(&self, payload_json: &str, format: &str) -> Result<String, String> {
        let format = format.parse().map_err(|error| format!("{error:#}"))?;
        let engine = Engine {
            catalog: &self.bundle.catalog,
            rules: &self.bundle.rules,
            registry: &self.registry,
        };
        let output = import_external_json_with_engine(&engine, payload_json, format)
            .map_err(|error| format!("{error:#}"))?;
        serde_json::to_string(&output).map_err(|error| format!("结果 JSON 序列化失败：{error}"))
    }

    pub fn build_preset_input_rust(&self, request_json: &str) -> Result<String, String> {
        self.evaluate_json(request_json, preset::build_calculation_input)
    }

    pub fn list_agent_presets_rust(&self, agent_id: u64) -> Result<String, String> {
        let output = preset::list_agent_presets(
            &self.bundle.catalog,
            &self.bundle.rules,
            EntityId(agent_id),
        )
        .map_err(|error| format!("{error:#}"))?;
        serde_json::to_string(&output).map_err(|error| format!("结果 JSON 序列化失败：{error}"))
    }

    pub fn list_field_presets_rust(&self, filter: Option<&str>) -> Result<String, String> {
        let output = preset::list_field_presets(&self.bundle.catalog, &self.bundle.rules, filter)
            .map_err(|error| format!("{error:#}"))?;
        serde_json::to_string(&output).map_err(|error| format!("结果 JSON 序列化失败：{error}"))
    }

    fn evaluate_json<I: DeserializeOwned, O: Serialize, E: Display>(
        &self,
        json: &str,
        evaluate: impl FnOnce(&Engine<'_>, &I) -> Result<O, E>,
    ) -> Result<String, String> {
        let input =
            serde_json::from_str(json).map_err(|error| format!("输入 JSON 解析失败：{error}"))?;
        let engine = Engine {
            catalog: &self.bundle.catalog,
            rules: &self.bundle.rules,
            registry: &self.registry,
        };
        let output = evaluate(&engine, &input).map_err(|error| format!("{error:#}"))?;
        serde_json::to_string(&output).map_err(|error| format!("结果 JSON 序列化失败：{error}"))
    }
}

fn collect_hit_state_tags<'a>(condition: &'a Condition, out: &mut BTreeSet<&'a str>) {
    match condition {
        Condition::HitHasTag(tag) => {
            out.insert(&tag.0);
        }
        Condition::And(items) | Condition::Or(items) => {
            for item in items {
                collect_hit_state_tags(item, out);
            }
        }
        Condition::Not(inner) => collect_hit_state_tags(inner, out),
        _ => {}
    }
}

fn to_js_error(error: impl Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}
