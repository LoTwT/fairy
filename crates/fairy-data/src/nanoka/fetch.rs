use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{blocking::Client, header::RETRY_AFTER, redirect};

use super::{
    policy::{
        ENTITIES, HOST, LANGUAGES, MAX_ASSETS, MAX_RESPONSE_BYTES, MAX_RUN_BYTES, allowed_url,
        check_detail, check_manifest, index_ids, validate_version,
    },
    snapshot::{Snapshot, create_snapshot},
};

const SLOTS: usize = 2;
const START_INTERVAL: Duration = Duration::from_millis(250);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);
const ATTEMPTS: u32 = 3;

struct Budget {
    remaining: AtomicUsize,
    response_limit: usize,
}

impl Budget {
    fn read(&self, mut body: impl Read) -> std::result::Result<Vec<u8>, AttemptError> {
        let mut bytes = Vec::new();
        let mut chunk = [0; 8192];
        loop {
            let allowed = (self.response_limit - bytes.len())
                .saturating_add(1)
                .min(chunk.len());
            let size = body
                .read(&mut chunk[..allowed])
                .map_err(|error| AttemptError::Retry(error.into(), None))?;
            if size == 0 {
                return Ok(bytes);
            }
            self.remaining
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |remaining| {
                    remaining.checked_sub(size)
                })
                .map_err(|_| AttemptError::Fatal(anyhow::anyhow!("抓取超过单轮字节预算")))?;
            if size > self.response_limit - bytes.len() {
                return Err(AttemptError::Fatal(anyhow::anyhow!(
                    "响应超过单响应字节预算"
                )));
            }
            bytes.extend_from_slice(&chunk[..size]);
        }
    }
}

struct Downloader {
    client: Client,
    next_start: Mutex<Instant>,
    budget: Budget,
}

enum AttemptError {
    Retry(anyhow::Error, Option<Duration>),
    Fatal(anyhow::Error),
}

impl Downloader {
    fn get(&self, url: &str) -> Result<Vec<u8>> {
        let url = allowed_url(url)?;
        retry(
            || self.attempt(url),
            |ceiling| rand::random_range(ceiling / 2..=ceiling),
            thread::sleep,
        )
        .with_context(|| format!("抓取 {url}"))
    }

    fn attempt(&self, url: &str) -> std::result::Result<Vec<u8>, AttemptError> {
        {
            let mut next = self.next_start.lock().expect("start scheduler lock");
            thread::sleep(next.saturating_duration_since(Instant::now()));
            *next = Instant::now() + START_INTERVAL;
        }
        let response = self.client.get(url).send().map_err(|error| {
            if error.is_timeout() || error.is_connect() || error.is_request() {
                AttemptError::Retry(error.into(), None)
            } else {
                AttemptError::Fatal(error.into())
            }
        })?;
        let status = response.status();
        if !status.is_success() {
            let error = anyhow::anyhow!("HTTP {status}");
            return Err(if matches!(status.as_u16(), 429 | 502 | 503 | 504) {
                let delay = match response.headers().get(RETRY_AFTER) {
                    None => None,
                    Some(value) => match value
                        .to_str()
                        .ok()
                        .and_then(|value| retry_after(value, SystemTime::now()))
                    {
                        Some(delay) if delay <= MAX_RETRY_DELAY => Some(delay),
                        _ => {
                            return Err(AttemptError::Fatal(
                                error.context("Retry-After 无效或超过最大等待时间"),
                            ));
                        }
                    },
                };
                AttemptError::Retry(error, delay)
            } else {
                AttemptError::Fatal(error)
            });
        }
        if let Some(length) = response.content_length() {
            if length > self.budget.response_limit as u64 {
                return Err(AttemptError::Fatal(anyhow::anyhow!(
                    "Content-Length 超过单响应字节预算"
                )));
            }
            if length > self.budget.remaining.load(Ordering::Relaxed) as u64 {
                return Err(AttemptError::Fatal(anyhow::anyhow!(
                    "Content-Length 超过单轮剩余字节预算"
                )));
            }
        }
        self.budget.read(response)
    }
}

fn retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    value.parse().ok().map(Duration::from_secs).or_else(|| {
        httpdate::parse_http_date(value)
            .ok()
            .map(|date| date.duration_since(now).unwrap_or_default())
    })
}

fn retry<T>(
    mut attempt: impl FnMut() -> std::result::Result<T, AttemptError>,
    mut jitter_ms: impl FnMut(u64) -> u64,
    mut sleep: impl FnMut(Duration),
) -> Result<T> {
    for index in 0..ATTEMPTS {
        match attempt() {
            Ok(value) => return Ok(value),
            Err(AttemptError::Retry(error, delay)) if index + 1 < ATTEMPTS => {
                let delay = delay.unwrap_or_else(|| {
                    let ceiling = (250_u64 << index).min(MAX_RETRY_DELAY.as_millis() as u64);
                    Duration::from_millis(jitter_ms(ceiling).clamp(ceiling / 2, ceiling))
                });
                ensure!(
                    delay <= MAX_RETRY_DELAY,
                    "{error}：Retry-After 超过最大等待时间"
                );
                sleep(delay);
            }
            Err(AttemptError::Retry(error, _) | AttemptError::Fatal(error)) => return Err(error),
        }
    }
    unreachable!("retry loop returns on the final attempt")
}

pub fn fetch(root: &Path, version: &str) -> Result<Snapshot> {
    validate_version(version)?;
    fs::create_dir_all(root)?;
    let target = root.join(version);
    match fs::symlink_metadata(&target) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(_) => bail!("快照路径已存在：{}", target.display()),
    }

    let client = Client::builder()
        .redirect(redirect::Policy::none())
        .retry(reqwest::retry::never())
        .https_only(true)
        .timeout(Duration::from_secs(30))
        .user_agent("fairy-data-source/0.2 (+https://github.com/LoTwT/fairy)")
        .build()?;
    let downloader = Downloader {
        client,
        next_start: Mutex::new(Instant::now()),
        budget: Budget {
            remaining: AtomicUsize::new(MAX_RUN_BYTES),
            response_limit: MAX_RESPONSE_BYTES,
        },
    };
    let manifest = downloader.get(&format!("{HOST}/manifest.json"))?;
    check_manifest(&manifest, Some(version))?;
    let staging = tempfile::Builder::new()
        .prefix(".staging-")
        .tempdir_in(root)?;
    let directory = staging.path();
    File::create_new(directory.join("manifest.json"))?.write_all(&manifest)?;
    let mut assets = 1;
    for entity in ENTITIES {
        let endpoint = format!("{HOST}/zzz/{version}");
        let path = format!("{entity}.json");
        let index = downloader.get(&format!("{endpoint}/{path}"))?;
        let ids = index_ids(&index, &path)?;
        assets += 1 + ids.len() * LANGUAGES.len();
        ensure!(assets <= MAX_ASSETS, "抓取超过文件数量上限");
        File::create_new(directory.join(path))?.write_all(&index)?;
        for language in LANGUAGES {
            fs::create_dir_all(directory.join(language).join(entity))?;
        }
        let failed = AtomicBool::new(false);
        thread::scope(|scope| -> Result<()> {
            let workers: Vec<_> = (0..SLOTS)
                .map(|slot| {
                    let downloader = &downloader;
                    let ids = &ids;
                    let endpoint = &endpoint;
                    let failed = &failed;
                    scope.spawn(move || -> Result<()> {
                        for task in (slot..ids.len() * LANGUAGES.len()).step_by(SLOTS) {
                            if failed.load(Ordering::Relaxed) {
                                break;
                            }
                            let language = LANGUAGES[task % LANGUAGES.len()];
                            let id = &ids[task / LANGUAGES.len()];
                            let path = format!("{language}/{entity}/{id}.json");
                            let result = (|| -> Result<()> {
                                let bytes = downloader.get(&format!("{endpoint}/{path}"))?;
                                check_detail(&bytes, &path)?;
                                File::create_new(directory.join(path))?.write_all(&bytes)?;
                                Ok(())
                            })();
                            if result.is_err() {
                                failed.store(true, Ordering::Relaxed);
                                return result;
                            }
                        }
                        Ok(())
                    })
                })
                .collect();
            let mut result = Ok(());
            for worker in workers {
                let current = worker
                    .join()
                    .map_err(|_| anyhow::anyhow!("Nanoka 下载线程异常退出"))
                    .and_then(|value| value);
                result = result.and(current);
            }
            result
        })?;
    }
    let snapshot = create_snapshot(directory, version, true)?;
    publish(directory, &target)?;
    Ok(snapshot)
}

#[cfg(any(target_os = "linux", target_vendor = "apple", target_os = "redox"))]
fn publish(source: &Path, destination: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, source, CWD, destination, RenameFlags::NOREPLACE)
        .with_context(|| format!("原子发布快照 {}", destination.display()))
}

#[cfg(windows)]
fn publish(source: &Path, destination: &Path) -> Result<()> {
    // Windows MoveFileEx rejects an existing destination directory.
    fs::rename(source, destination)
        .with_context(|| format!("原子发布快照 {}", destination.display()))
}

#[cfg(not(any(
    target_os = "linux",
    target_vendor = "apple",
    target_os = "redox",
    windows
)))]
fn publish(_source: &Path, _destination: &Path) -> Result<()> {
    bail!("此平台缺少专用的目录原子发布实现")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_only_transient_errors_and_honors_delay_limit() {
        let mut attempts = 0;
        let mut waits = Vec::new();
        let result = retry(
            || {
                attempts += 1;
                let error = anyhow::anyhow!("attempt {attempts}");
                match attempts {
                    1 => Err(AttemptError::Retry(error, Some(Duration::from_secs(2)))),
                    2 => Err(AttemptError::Retry(error, None)),
                    _ => Err::<(), _>(AttemptError::Retry(error, None)),
                }
            },
            |ceiling| ceiling - 37,
            |wait| waits.push(wait),
        );
        assert_eq!(result.unwrap_err().to_string(), "attempt 3");
        assert_eq!(waits, [Duration::from_secs(2), Duration::from_millis(463)]);
        assert!(
            retry(
                || Err::<(), _>(AttemptError::Retry(
                    anyhow::anyhow!("HTTP 429"),
                    Some(Duration::from_secs(120))
                )),
                |_| panic!(),
                |_| panic!()
            )
            .is_err()
        );
        assert!(
            retry(
                || Err::<(), _>(AttemptError::Fatal(anyhow::anyhow!("HTTP 302"))),
                |_| panic!(),
                |_| panic!()
            )
            .is_err()
        );
    }

    #[test]
    fn streaming_uses_a_shared_budget_and_counts_rejected_bytes() {
        let budget = Budget {
            remaining: AtomicUsize::new(6),
            response_limit: 3,
        };
        assert!(budget.read(&b"abcd"[..]).is_err());
        assert_eq!(budget.remaining.load(Ordering::Relaxed), 2);
        assert!(matches!(budget.read(&b"xy"[..]), Ok(bytes) if bytes == b"xy"));
        assert!(budget.read(&b"z"[..]).is_err());
    }

    #[test]
    #[cfg(any(target_os = "linux", target_vendor = "apple", windows))]
    fn publication_never_replaces_existing_target() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join(".staging");
        let target = root.path().join("3.3");
        fs::create_dir(&source)?;
        fs::create_dir(&target)?;
        assert!(publish(&source, &target).is_err());
        assert!(source.is_dir());
        fs::remove_dir(&target)?;
        publish(&source, &target)?;
        assert!(!source.exists() && target.is_dir());
        Ok(())
    }
}
