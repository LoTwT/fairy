use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Map, Value};

pub const ENTITIES: [&str; 8] = [
    "character",
    "equipment",
    "weapon",
    "bangboo",
    "monster",
    "shiyu",
    "simul",
    "boss",
];
pub const LANGUAGES: [&str; 2] = ["zh", "en"];
pub const HOST: &str = "https://static.nanoka.cc";
pub const FORMAT: &str = "fairy-nanoka-snapshot/v1";
pub const SOURCE: &str = "nanoka-zzz";
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_RUN_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_ASSETS: usize = 25_000;
const MAX_INDEX_RECORDS: usize = 10_000;

pub fn validate_version(version: &str) -> Result<()> {
    let mut bytes = version.bytes();
    ensure!(
        version.len() <= 128
            && bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
            && bytes.all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b)),
        "不安全的 Nanoka 版本号 {version:?}"
    );
    Ok(())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && (id == "0" || !id.starts_with('0'))
        && id.bytes().all(|b| b.is_ascii_digit())
}

pub fn valid_asset(path: &str) -> bool {
    if path == "manifest.json" {
        return true;
    }
    let Some(stem) = path.strip_suffix(".json") else {
        return false;
    };
    let mut segments = stem.split('/');
    match (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) {
        (Some(entity), None, None, None) => ENTITIES.contains(&entity),
        (Some(lang), Some(entity), Some(id), None) => {
            LANGUAGES.contains(&lang) && ENTITIES.contains(&entity) && valid_id(id)
        }
        _ => false,
    }
}

/// Examine the original spelling before URL parsing can normalize a path.
pub fn allowed_url(url: &str) -> Result<&str> {
    if url == format!("{HOST}/manifest.json") {
        return Ok(url);
    }
    let (version, path) = url
        .strip_prefix(&format!("{HOST}/zzz/"))
        .and_then(|rest| rest.split_once('/'))
        .context("URL 不在 Nanoka allowlist 内")?;
    validate_version(version)?;
    ensure!(
        path != "manifest.json" && valid_asset(path),
        "URL 路径不在 Nanoka allowlist 内"
    );
    Ok(url)
}

#[derive(Deserialize)]
struct Manifest {
    zzz: Versions,
}

#[derive(Deserialize)]
struct Versions {
    live: String,
    latest: String,
    available: Vec<String>,
}

pub fn check_manifest(bytes: &[u8], version: Option<&str>) -> Result<()> {
    let Manifest { zzz } = serde_json::from_slice(bytes).context("manifest.json 的版本字段无效")?;
    ensure!(
        (1..=1000).contains(&zzz.available.len()),
        "manifest available 数量无效"
    );
    let mut versions = BTreeSet::new();
    for candidate in &zzz.available {
        validate_version(candidate)?;
        ensure!(
            versions.insert(candidate.to_ascii_lowercase()),
            "manifest 版本重复或大小写冲突 {candidate}"
        );
    }
    for candidate in [Some(zzz.live.as_str()), Some(zzz.latest.as_str()), version]
        .into_iter()
        .flatten()
    {
        ensure!(
            zzz.available.iter().any(|item| item == candidate),
            "版本 {candidate} 不在 manifest available 中"
        );
    }
    Ok(())
}

pub fn index_ids(bytes: &[u8], path: &str) -> Result<Vec<String>> {
    let index: BTreeMap<String, Map<String, Value>> =
        serde_json::from_slice(bytes).with_context(|| format!("{path} 必须是 ID 到对象的索引"))?;
    ensure!(
        (1..=MAX_INDEX_RECORDS).contains(&index.len()),
        "{path} 的实体数量超出限制"
    );
    for id in index.keys() {
        ensure!(valid_id(id), "{path} 包含非法实体 ID {id:?}");
    }
    Ok(index.into_keys().collect())
}

pub fn check_detail(bytes: &[u8], path: &str) -> Result<()> {
    serde_json::from_slice::<Map<String, Value>>(bytes)
        .with_context(|| format!("{path} 必须是 UTF-8 JSON 对象"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_only_admits_canonical_endpoints() {
        for path in [
            "manifest.json",
            "zzz/3.3/weapon.json",
            "zzz/3.3+42/zh/boss/69001.json",
        ] {
            assert!(allowed_url(&format!("{HOST}/{path}")).is_ok(), "{path}");
        }
        for url in [
            "http://static.nanoka.cc/manifest.json",
            "https://static.nanoka.cc.evil.invalid/manifest.json",
            "https://static.nanoka.cc:443/manifest.json",
            "https://static.nanoka.cc@evil.invalid/manifest.json",
            "https://static.nanoka.cc/zzz/../manifest.json",
            "https://static.nanoka.cc/zzz/%2e%2e/weapon.json",
            "https://static.nanoka.cc/zzz/3.3/zh/boss/01.json",
            "https://static.nanoka.cc/zzz/3.3/zh/boss/1.json#fragment",
            "https://static.nanoka.cc/zzz/3.3/weapon.json?",
        ] {
            assert!(allowed_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn validates_version_and_channel_membership() {
        for version in ["", ".", "..", "../3.3", " 3.3", "3.3/", "3.3%2f", "三"] {
            assert!(validate_version(version).is_err(), "{version:?}");
        }
        assert!(validate_version("3.3.12+17625891").is_ok());
        let manifest = br#"{"zzz":{"live":"3.3","latest":"3.4","available":["3.3","3.4"]}}"#;
        assert!(check_manifest(manifest, Some("3.3")).is_ok());
        assert!(check_manifest(manifest, Some("3.2")).is_err());
        let conflict = br#"{"zzz":{"live":"X","latest":"x","available":["X","x"]}}"#;
        assert!(check_manifest(conflict, None).is_err());
    }
}
