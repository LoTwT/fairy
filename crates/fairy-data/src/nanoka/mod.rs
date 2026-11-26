mod fetch;
mod policy;
mod snapshot;

pub use fetch::fetch;
pub use policy::{ENTITIES, LANGUAGES, validate_version};
pub use snapshot::{Snapshot, seal, sha256, verify};

#[cfg(test)]
pub(crate) mod test_support {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use super::{ENTITIES, LANGUAGES};

    pub(crate) fn minimal_snapshot(root: &Path, character: &[u8]) -> anyhow::Result<PathBuf> {
        let directory = root.join("3.3");
        fs::create_dir(&directory)?;
        fs::write(
            directory.join("manifest.json"),
            br#"{"zzz":{"live":"3.3","latest":"3.3","available":["3.3"]}}"#,
        )?;
        for entity in ENTITIES {
            fs::write(directory.join(format!("{entity}.json")), br#"{"1":{}}"#)?;
            for language in LANGUAGES {
                let details = directory.join(language).join(entity);
                fs::create_dir_all(&details)?;
                let bytes = if (language, entity) == ("zh", "character") {
                    character
                } else {
                    b"{}"
                };
                fs::write(details.join("1.json"), bytes)?;
            }
        }
        Ok(directory)
    }
}
