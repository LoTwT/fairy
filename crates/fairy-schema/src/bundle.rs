use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{NormalizedCatalog, RuleCatalog};

pub const RUNTIME_BUNDLE_SCHEMA_VERSION: u32 = 1;

/// Normalized data and audited rules for offline evaluation.
#[derive(Debug, Deserialize, Serialize)]
pub struct RuntimeBundle {
    pub schema_version: u32,
    pub game_version: String,
    /// The SHA-256 snapshot identity recorded as `snapshot_id` in the catalog.
    pub snapshot_sha256: String,
    pub catalog: NormalizedCatalog,
    pub rules: RuleCatalog,
}

#[derive(Debug, Error)]
pub enum RuntimeBundleError {
    #[error("静态运行包 schema_version 不受支持（实际 {actual}，支持 {supported}）")]
    UnsupportedSchema { actual: u32, supported: u32 },
    #[error("静态运行包游戏版本不一致（包 {bundle:?}，目录 {catalog:?}，规则 {rules:?}）")]
    GameVersionMismatch {
        bundle: String,
        catalog: String,
        rules: String,
    },
    #[error("静态运行包快照 SHA-256 格式无效")]
    InvalidSnapshotSha256,
    #[error("静态运行包快照 SHA-256 与目录的 snapshot_id 不一致")]
    SnapshotMismatch,
    #[error("静态运行包 JSON 解析失败：{0}")]
    Decode(#[source] serde_json::Error),
    #[error("静态运行包 JSON 序列化失败：{0}")]
    Encode(#[source] serde_json::Error),
}

impl RuntimeBundle {
    pub fn new(catalog: NormalizedCatalog, rules: RuleCatalog) -> Result<Self, RuntimeBundleError> {
        let bundle = Self {
            schema_version: RUNTIME_BUNDLE_SCHEMA_VERSION,
            game_version: catalog.version.clone(),
            snapshot_sha256: catalog.snapshot_id.clone(),
            catalog,
            rules,
        };
        bundle.validate()?;
        Ok(bundle)
    }

    pub fn validate(&self) -> Result<(), RuntimeBundleError> {
        if self.schema_version != RUNTIME_BUNDLE_SCHEMA_VERSION {
            return Err(RuntimeBundleError::UnsupportedSchema {
                actual: self.schema_version,
                supported: RUNTIME_BUNDLE_SCHEMA_VERSION,
            });
        }
        if self.game_version.trim().is_empty()
            || self.game_version != self.catalog.version
            || self.game_version != self.rules.version
        {
            return Err(RuntimeBundleError::GameVersionMismatch {
                bundle: self.game_version.clone(),
                catalog: self.catalog.version.clone(),
                rules: self.rules.version.clone(),
            });
        }
        if self.snapshot_sha256.len() != 64
            || !self
                .snapshot_sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
        {
            return Err(RuntimeBundleError::InvalidSnapshotSha256);
        }
        if self.snapshot_sha256 != self.catalog.snapshot_id {
            return Err(RuntimeBundleError::SnapshotMismatch);
        }
        Ok(())
    }

    pub fn from_json(json: &str) -> Result<Self, RuntimeBundleError> {
        let bundle: Self = serde_json::from_str(json).map_err(RuntimeBundleError::Decode)?;
        bundle.validate()?;
        Ok(bundle)
    }

    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, RuntimeBundleError> {
        let bundle: Self = serde_json::from_slice(bytes).map_err(RuntimeBundleError::Decode)?;
        bundle.validate()?;
        Ok(bundle)
    }

    pub fn to_json(&self) -> Result<String, RuntimeBundleError> {
        self.validate()?;
        serde_json::to_string(self).map_err(RuntimeBundleError::Encode)
    }
}
