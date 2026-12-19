//! The whisper model files in a directory the caller names, and
//! downloading one from Hugging Face.
//!
//! The primary model is `ggml-small.en.bin` (466 MB);
//! `ggml-base.en.bin` (142 MB) is used when only it is present, and
//! when the primary cannot be downloaded. A download goes to a
//! temporary name and is renamed when complete, so an interrupted one
//! is never mistaken for a model.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::error::Error;

const BASE_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
const CHUNK: usize = 1 << 16;
/// Milliseconds between progress reports.
const REPORT_EVERY_MS: u128 = 200;
/// A read that waits longer than this fails, so a cancel is noticed.
const READ_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    /// `ggml-small.en.bin`, the primary.
    Small,
    /// `ggml-base.en.bin`, the fallback.
    Base,
}

impl ModelKind {
    pub fn file_name(self) -> &'static str {
        match self {
            ModelKind::Small => "ggml-small.en.bin",
            ModelKind::Base => "ggml-base.en.bin",
        }
    }

    pub fn url(self) -> String {
        format!("{BASE_URL}/{}", self.file_name())
    }

    /// The model's file in `dir`.
    pub fn path(self, dir: &Path) -> PathBuf {
        dir.join(self.file_name())
    }
}

/// The model to use given which files exist: the primary, else the
/// fallback.
pub fn choose(
    exists: impl Fn(ModelKind) -> bool,
) -> Option<ModelKind> {
    [ModelKind::Small, ModelKind::Base]
        .into_iter()
        .find(|kind| exists(*kind))
}

/// The model in `dir`, if there is one.
pub fn find(dir: &Path) -> Option<(ModelKind, PathBuf)> {
    let kind = choose(|kind| kind.path(dir).is_file())?;
    Some((kind, kind.path(dir)))
}

/// Stops a download from another thread. Clones share the flag.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// How far a download has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub kind: ModelKind,
    pub downloaded: u64,
    /// From the server's `content-length`, when it sends one.
    pub total: Option<u64>,
}

impl Progress {
    /// 0..1 of the download, when the total is known.
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total.filter(|t| *t > 0)?;
        Some((self.downloaded as f64 / total as f64).min(1.0) as f32)
    }
}

/// The model in `dir`, downloaded first if there is none: the
/// primary, and the fallback when that fails (but not when it is
/// cancelled). Blocks until done; `on_progress` is called on this
/// thread.
pub fn ensure(
    dir: &Path,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(Progress),
) -> Result<PathBuf, Error> {
    if let Some((_, path)) = find(dir) {
        return Ok(path);
    }
    match download(dir, ModelKind::Small, cancel, &mut on_progress) {
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(_) => {
            download(dir, ModelKind::Base, cancel, &mut on_progress)
        }
        done => done,
    }
}

/// Downloads `kind` into `dir` (created if missing), unless it is
/// there. Blocks until done, cancelled ([`Error::Cancelled`]) or
/// failed; nothing is left at the model's path unless the download
/// completed.
pub fn download(
    dir: &Path,
    kind: ModelKind,
    cancel: &CancelToken,
    on_progress: &mut impl FnMut(Progress),
) -> Result<PathBuf, Error> {
    let path = kind.path(dir);
    if path.is_file() {
        return Ok(path);
    }
    let io = |path: &Path| {
        let path = path.to_path_buf();
        move |source| Error::Io { path, source }
    };
    fs::create_dir_all(dir).map_err(io(dir))?;
    let part = path.with_extension("part");
    let url = kind.url();
    let result = fetch(&url, &part, kind, cancel, on_progress);
    if let Err(e) = result {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    fs::rename(&part, &path).map_err(io(&path))?;
    Ok(path)
}

fn fetch(
    url: &str,
    to: &Path,
    kind: ModelKind,
    cancel: &CancelToken,
    on_progress: &mut impl FnMut(Progress),
) -> Result<(), Error> {
    let download = |source| Error::Download {
        url: url.to_string(),
        source: Box::new(source),
    };
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(READ_TIMEOUT))
        .timeout_per_read(Some(READ_TIMEOUT))
        .build()
        .new_agent();
    let response = agent.get(url).call().map_err(download)?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());
    let mut body = response
        .into_body()
        .into_with_config()
        .limit(u64::MAX)
        .reader();
    let mut file =
        fs::File::create(to).map_err(|source| Error::Io {
            path: to.to_path_buf(),
            source,
        })?;
    copy(&mut body, &mut file, total, cancel, |downloaded| {
        on_progress(Progress {
            kind,
            downloaded,
            total,
        });
    })
    .map_err(|e| match e {
        CopyError::Cancelled => Error::Cancelled,
        CopyError::Short(got) => Error::ShortDownload {
            url: url.to_string(),
            got,
            expected: total.unwrap_or(got),
        },
        CopyError::Io(source) => Error::Io {
            path: to.to_path_buf(),
            source,
        },
    })?;
    file.sync_all().map_err(|source| Error::Io {
        path: to.to_path_buf(),
        source,
    })
}

#[derive(Debug)]
enum CopyError {
    Cancelled,
    /// The bytes received, fewer than the total.
    Short(u64),
    Io(std::io::Error),
}

/// Copies `from` to `to`, checking `cancel` before each chunk and
/// calling `on_progress` with the bytes so far every 200 ms and at
/// the end.
fn copy(
    from: &mut impl Read,
    to: &mut impl Write,
    total: Option<u64>,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(u64),
) -> Result<u64, CopyError> {
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    let mut reported = Instant::now();
    on_progress(0);
    loop {
        if cancel.is_cancelled() {
            return Err(CopyError::Cancelled);
        }
        let n = from.read(&mut buf).map_err(CopyError::Io)?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n]).map_err(CopyError::Io)?;
        done += n as u64;
        if reported.elapsed().as_millis() >= REPORT_EVERY_MS {
            reported = Instant::now();
            on_progress(done);
        }
    }
    on_progress(done);
    match total {
        Some(t) if t != done => Err(CopyError::Short(done)),
        _ => Ok(done),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn the_primary_wins_and_the_fallback_stands_in() {
        let has = |small: bool, base: bool| {
            move |kind| match kind {
                ModelKind::Small => small,
                ModelKind::Base => base,
            }
        };
        assert_eq!(choose(has(true, true)), Some(ModelKind::Small));
        assert_eq!(choose(has(true, false)), Some(ModelKind::Small));
        assert_eq!(choose(has(false, true)), Some(ModelKind::Base));
        assert_eq!(choose(has(false, false)), None);
    }

    #[test]
    fn a_model_is_a_file_of_the_cache_directory() {
        let dir = Path::new("/cache");
        assert_eq!(
            ModelKind::Small.path(dir),
            Path::new("/cache/ggml-small.en.bin")
        );
        assert!(ModelKind::Base.url().ends_with("/ggml-base.en.bin"));
    }

    #[test]
    fn copy_reports_progress_to_the_end() {
        let data = vec![7u8; CHUNK * 3 + 5];
        let mut out = vec![];
        let mut seen = vec![];
        let n = copy(
            &mut Cursor::new(&data),
            &mut out,
            Some(data.len() as u64),
            &CancelToken::default(),
            |d| seen.push(d),
        )
        .unwrap();
        assert_eq!(n, data.len() as u64);
        assert_eq!(out, data);
        assert_eq!(seen.first(), Some(&0));
        assert_eq!(seen.last(), Some(&(data.len() as u64)));
        assert!(seen.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn copy_stops_when_cancelled() {
        let cancel = CancelToken::default();
        let clone = cancel.clone();
        let data = vec![0u8; CHUNK * 10];
        let mut out = vec![];
        // Cancelled from the progress report, as another thread
        // would.
        let result = copy(
            &mut Cursor::new(&data),
            &mut out,
            None,
            &cancel,
            |_| clone.cancel(),
        );
        assert!(matches!(result, Err(CopyError::Cancelled)));
        assert!(out.len() < data.len());
    }

    #[test]
    fn a_truncated_body_is_an_error() {
        let data = vec![0u8; 1000];
        let result = copy(
            &mut Cursor::new(&data),
            &mut vec![],
            Some(2000),
            &CancelToken::default(),
            |_| {},
        );
        assert!(matches!(result, Err(CopyError::Short(1000))));
    }

    #[test]
    fn progress_is_a_fraction_when_the_total_is_known() {
        let mut p = Progress {
            kind: ModelKind::Small,
            downloaded: 50,
            total: Some(200),
        };
        assert_eq!(p.fraction(), Some(0.25));
        p.total = None;
        assert_eq!(p.fraction(), None);
    }
}
