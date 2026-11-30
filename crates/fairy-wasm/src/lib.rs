//! JSON bindings for evaluating an offline runtime bundle.

use std::fmt::Display;

use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{EntityId, RuntimeBundle, RuntimeBundleError};
use fairy_solver::{analysis, import::import_external_json_with_engine, optimizer, preset};
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen::prelude::*;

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

    pub fn version(&self) -> String {
        self.bundle.game_version.clone()
    }

    pub fn summary_json(&self) -> Result<String, JsValue> {
        self.summary_json_rust().map_err(to_js_error)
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

fn to_js_error(error: impl Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}
