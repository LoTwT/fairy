use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::policy::{
    ENTITIES, FORMAT, LANGUAGES, MAX_ASSETS, MAX_RESPONSE_BYTES, MAX_RUN_BYTES, SOURCE,
    check_detail, check_manifest, index_ids, valid_asset, validate_version,
};

pub const SNAPSHOT_FILE: &str = "snapshot.json";
const MAX_SNAPSHOT_METADATA: usize = 5 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub format: String,
    pub source_id: String,
    pub version: String,
    pub upstream_manifest_sha256: String,
    #[serde(flatten)]
    pub origin: Origin,
    pub languages: Vec<String>,
    pub entities: Vec<String>,
    pub files: Vec<FileEntry>,
    pub snapshot_id: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "origin",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Origin {
    Fetch { captured_at: String },
    Seal { sealed_at: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FileEntry {
    pub path: String,
    pub sha256: String,
    pub bytes: usize,
}

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn entry(path: String, bytes: &[u8]) -> FileEntry {
    FileEntry {
        path,
        sha256: sha256(bytes),
        bytes: bytes.len(),
    }
}

fn snapshot_id(files: &[FileEntry]) -> String {
    let mut files: Vec<_> = files
        .iter()
        .filter(|file| file.path != "manifest.json")
        .collect();
    files.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    let mut digest = Sha256::new();
    for file in files {
        digest.update(format!("{} {} {}\n", file.sha256, file.bytes, file.path));
    }
    format!("{:x}", digest.finalize())
}

fn check_unique_subset(values: &[String], allowed: &[&str]) -> Result<()> {
    let unique: BTreeSet<_> = values.iter().map(String::as_str).collect();
    ensure!(
        !values.is_empty()
            && unique.len() == values.len()
            && unique.iter().all(|v| allowed.contains(v)),
        "无效的快照覆盖范围 {values:?}"
    );
    Ok(())
}

pub fn verify(root: &Path, version: &str) -> Result<Snapshot> {
    validate_version(version)?;
    let directory = root.join(version);
    ensure_directory(&directory)?;
    let metadata = read_limited(&directory.join(SNAPSHOT_FILE), MAX_SNAPSHOT_METADATA)?;
    let snapshot: Snapshot = serde_json::from_slice(&metadata).context("snapshot.json 格式无效")?;
    ensure!(
        snapshot.version == version && snapshot.format == FORMAT && snapshot.source_id == SOURCE,
        "snapshot.json 版本、格式或来源与请求不符"
    );
    check_unique_subset(&snapshot.languages, &LANGUAGES)?;
    check_unique_subset(&snapshot.entities, &ENTITIES)?;
    let timestamp = match &snapshot.origin {
        Origin::Fetch { captured_at } => captured_at,
        Origin::Seal { sealed_at } => sealed_at,
    };
    let stamp = DateTime::parse_from_rfc3339(timestamp).context("快照时间戳无效")?;
    ensure!(
        stamp.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true) == *timestamp,
        "快照时间戳必须为 UTC 毫秒格式"
    );
    let files = scan(
        &directory,
        version,
        &snapshot.entities,
        &snapshot.languages,
        true,
    )?;
    ensure!(files.len() == snapshot.files.len(), "快照文件清单数量错误");
    for (actual, declared) in files.iter().zip(&snapshot.files) {
        ensure!(
            actual == declared,
            "快照文件清单或校验失败：{}（声明 {}）",
            actual.path,
            declared.path
        );
    }
    check_identity(&files, &snapshot)?;
    Ok(snapshot)
}

fn check_identity(files: &[FileEntry], snapshot: &Snapshot) -> Result<()> {
    let upstream = files
        .iter()
        .find(|file| file.path == "manifest.json")
        .context("快照缺少 manifest.json")?;
    ensure!(
        upstream.sha256 == snapshot.upstream_manifest_sha256,
        "manifest.json 摘要不一致"
    );
    ensure!(
        snapshot_id(files) == snapshot.snapshot_id,
        "snapshotId 与文件清单不一致"
    );
    Ok(())
}

pub fn seal(root: &Path, version: &str) -> Result<Snapshot> {
    validate_version(version)?;
    let directory = root.join(version);
    create_snapshot(&directory, version, false)
}

pub(super) fn create_snapshot(directory: &Path, version: &str, fetched: bool) -> Result<Snapshot> {
    ensure_directory(directory)?;
    let languages = LANGUAGES.map(str::to_owned).to_vec();
    let entities = ENTITIES.map(str::to_owned).to_vec();
    let files = scan(directory, version, &entities, &languages, false)?;
    let upstream = files
        .iter()
        .find(|file| file.path == "manifest.json")
        .context("快照缺少 manifest.json")?;
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let snapshot = Snapshot {
        format: FORMAT.into(),
        source_id: SOURCE.into(),
        version: version.into(),
        origin: if fetched {
            Origin::Fetch { captured_at: now }
        } else {
            Origin::Seal { sealed_at: now }
        },
        languages,
        entities,
        upstream_manifest_sha256: upstream.sha256.clone(),
        snapshot_id: snapshot_id(&files),
        files,
    };
    // Stage beside the version directory so the exclusive final link stays on the same volume.
    let parent = directory.parent().context("快照目录缺少父目录")?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut temporary, &snapshot)?;
    temporary.write_all(b"\n")?;
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(directory.join(SNAPSHOT_FILE))?;
    Ok(snapshot)
}

fn ensure_directory(directory: &Path) -> Result<()> {
    let metadata =
        fs::symlink_metadata(directory).with_context(|| format!("读取 {}", directory.display()))?;
    ensure!(metadata.is_dir(), "{} 必须是普通目录", directory.display());
    Ok(())
}

fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let metadata =
        fs::symlink_metadata(path).with_context(|| format!("读取 {}", path.display()))?;
    ensure!(
        metadata.is_file() && metadata.len() <= limit as u64,
        "{} 不是普通文件或超出字节预算",
        path.display()
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "{} 超出字节预算", path.display());
    Ok(bytes)
}

fn scan(
    directory: &Path,
    version: &str,
    entities: &[String],
    languages: &[String],
    sealed: bool,
) -> Result<Vec<FileEntry>> {
    let mut inventory = BTreeSet::new();
    collect_files(directory, "", &mut inventory)?;
    if sealed {
        ensure!(inventory.remove(SNAPSHOT_FILE), "快照缺少 snapshot.json");
    }
    let mut files = Vec::new();
    let mut total_bytes = 0;
    let mut read = |path: String| -> Result<Vec<u8>> {
        ensure!(inventory.remove(path.as_str()), "快照缺少 {path}");
        ensure!(files.len() < MAX_ASSETS, "快照超过文件数量上限");
        let bytes = read_limited(
            &directory.join(&path),
            MAX_RESPONSE_BYTES.min(MAX_RUN_BYTES - total_bytes),
        )?;
        total_bytes += bytes.len();
        files.push(entry(path, &bytes));
        Ok(bytes)
    };
    check_manifest(&read("manifest.json".into())?, Some(version))?;
    for entity in entities {
        let path = format!("{entity}.json");
        let ids = index_ids(&read(path.clone())?, &path)?;
        for lang in languages {
            for id in &ids {
                let path = format!("{lang}/{entity}/{id}.json");
                check_detail(&read(path.clone())?, &path)?;
            }
        }
    }
    ensure!(
        inventory.is_empty(),
        "快照含额外文件：{:?}",
        inventory.iter().take(5).collect::<Vec<_>>()
    );
    files.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    Ok(files)
}

fn collect_files(directory: &Path, prefix: &str, files: &mut BTreeSet<String>) -> Result<()> {
    let mut has_entries = false;
    for item in fs::read_dir(directory)? {
        has_entries = true;
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("快照路径必须是 UTF-8"))?;
        let path = format!("{prefix}{name}");
        let kind = item.file_type()?;
        if kind.is_dir() {
            let allowed = if prefix.is_empty() {
                LANGUAGES.contains(&name.as_str())
            } else {
                LANGUAGES
                    .iter()
                    .any(|lang| prefix.strip_suffix('/') == Some(*lang))
                    && ENTITIES.contains(&name.as_str())
            };
            ensure!(allowed, "快照含意外目录 {path}");
            collect_files(&item.path(), &format!("{path}/"), files)?;
        } else {
            ensure!(
                kind.is_file() && (valid_asset(&path) || path == SNAPSHOT_FILE),
                "快照含非法文件 {path}"
            );
            ensure!(files.len() <= MAX_ASSETS, "快照超过文件数量上限");
            files.insert(path);
        }
    }
    ensure!(has_entries, "快照含空目录 {}", directory.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_excludes_only_manifest_and_sorts_paths() {
        let mut files = vec![
            entry("weapon.json".into(), b"two"),
            entry("character.json".into(), b"one"),
            entry("manifest.json".into(), b"old"),
        ];
        let expected = sha256(
            format!(
                "{} 3 character.json\n{} 3 weapon.json\n",
                sha256(b"one"),
                sha256(b"two")
            )
            .as_bytes(),
        );
        assert_eq!(snapshot_id(&files), expected);
        files[2] = entry("manifest.json".into(), b"different");
        assert_eq!(snapshot_id(&files), expected);
        files[0] = entry("weapon.json".into(), b"changed");
        assert_ne!(snapshot_id(&files), expected);
    }

    #[test]
    fn seal_is_exclusive_and_verify_checks_bytes_and_inventory() -> Result<()> {
        let root = tempfile::tempdir()?;
        let directory = crate::nanoka::test_support::minimal_snapshot(root.path(), b"{}")?;
        let sealed = seal(root.path(), "3.3")?;
        assert!(seal(root.path(), "3.3").is_err());
        assert_eq!(verify(root.path(), "3.3")?.snapshot_id, sealed.snapshot_id);
        let path = directory.join("zh/boss/1.json");
        fs::write(&path, b"{ }")?;
        assert!(verify(root.path(), "3.3").is_err());
        fs::write(&path, b"{}")?;
        fs::create_dir(directory.join("extra"))?;
        assert!(verify(root.path(), "3.3").is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn verify_rejects_symlink_even_with_original_bytes() -> Result<()> {
        let root = tempfile::tempdir()?;
        let directory = crate::nanoka::test_support::minimal_snapshot(root.path(), b"{}")?;
        seal(root.path(), "3.3")?;
        let path = directory.join("zh/boss/1.json");
        let original = root.path().join("same-bytes.json");
        fs::rename(&path, &original)?;
        std::os::unix::fs::symlink(original, &path)?;
        let error = verify(root.path(), "3.3").unwrap_err();
        assert!(format!("{error:#}").contains("快照含非法文件 zh/boss/1.json"));
        Ok(())
    }

    #[test]
    fn seal_and_verify_require_version_in_upstream_manifest() -> Result<()> {
        let root = tempfile::tempdir()?;
        let directory = crate::nanoka::test_support::minimal_snapshot(root.path(), b"{}")?;
        let manifest = directory.join("manifest.json");
        let original = fs::read(&manifest)?;
        let other = br#"{"zzz":{"live":"3.4","latest":"3.4","available":["3.4"]}}"#;
        fs::write(&manifest, other)?;
        assert!(
            seal(root.path(), "3.3")
                .unwrap_err()
                .to_string()
                .contains("不在 manifest available")
        );
        assert!(!directory.join(SNAPSHOT_FILE).exists());

        fs::write(&manifest, original)?;
        let mut snapshot = seal(root.path(), "3.3")?;
        // A matching manifest hash cannot substitute for version membership.
        fs::write(&manifest, other)?;
        snapshot.upstream_manifest_sha256 = sha256(other);
        let file = snapshot
            .files
            .iter_mut()
            .find(|entry| entry.path == "manifest.json")
            .unwrap();
        *file = entry("manifest.json".into(), other);
        fs::write(
            directory.join(SNAPSHOT_FILE),
            serde_json::to_vec(&snapshot)?,
        )?;
        assert!(
            verify(root.path(), "3.3")
                .unwrap_err()
                .to_string()
                .contains("不在 manifest available")
        );
        Ok(())
    }
}
