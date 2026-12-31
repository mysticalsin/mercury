//! Speech models a person can download, and the files already on this computer.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use reqwest::{Response, StatusCode, header};
use serde::Serialize;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::error::{Error, Result};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    #[serde(skip)]
    pub file: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    pub english_only: bool,
    /// Five is best. The order of OpenAI's published word error rates.
    pub quality: u8,
    /// Five is fastest. The order of the time whisper.cpp needs for one clip.
    pub speed: u8,
}

/// The publisher's repository at a fixed revision, so a file cannot change under its checksum.
pub const SOURCE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/";

/// Best quality first, then fastest.
static WHISPER: &[Model] = &[
    Model {
        id: "large-v3",
        name: "Whisper Large v3",
        file: "ggml-large-v3.bin",
        bytes: 3_095_033_483,
        sha256: "64d182b440b98d5203c4f9bd541544d84c605196c4f7b845dfa11fb23594d1e2",
        english_only: false,
        quality: 5,
        speed: 1,
    },
    Model {
        id: "large-v3-turbo",
        name: "Whisper Large v3 Turbo",
        file: "ggml-large-v3-turbo.bin",
        bytes: 1_624_555_275,
        sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
        english_only: false,
        quality: 4,
        speed: 2,
    },
    Model {
        id: "large-v3-turbo-q5",
        name: "Whisper Large v3 Turbo, compact",
        file: "ggml-large-v3-turbo-q5_0.bin",
        bytes: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        english_only: false,
        quality: 4,
        speed: 2,
    },
    Model {
        id: "small.en",
        name: "Whisper Small, English",
        file: "ggml-small.en.bin",
        bytes: 487_614_201,
        sha256: "c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d",
        english_only: true,
        quality: 3,
        speed: 3,
    },
    Model {
        id: "small",
        name: "Whisper Small",
        file: "ggml-small.bin",
        bytes: 487_601_967,
        sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        english_only: false,
        quality: 3,
        speed: 3,
    },
    Model {
        id: "base.en",
        name: "Whisper Base, English",
        file: "ggml-base.en.bin",
        bytes: 147_964_211,
        sha256: "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002",
        english_only: true,
        quality: 2,
        speed: 4,
    },
    Model {
        id: "base",
        name: "Whisper Base",
        file: "ggml-base.bin",
        bytes: 147_951_465,
        sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        english_only: false,
        quality: 2,
        speed: 4,
    },
    Model {
        id: "tiny.en",
        name: "Whisper Tiny, English",
        file: "ggml-tiny.en.bin",
        bytes: 77_704_715,
        sha256: "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f",
        english_only: true,
        quality: 1,
        speed: 5,
    },
    Model {
        id: "tiny",
        name: "Whisper Tiny",
        file: "ggml-tiny.bin",
        bytes: 77_691_713,
        sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
        english_only: false,
        quality: 1,
        speed: 5,
    },
];

/// Every speech model a person can download: the Whisper models, then the TinyASR language packs.
/// Whisper comes first, so "the best one installed" stays a Whisper model whenever one is installed.
pub static CATALOGUE: std::sync::LazyLock<Vec<Model>> = std::sync::LazyLock::new(|| {
    WHISPER.iter().chain(crate::tinyasr::PACKS.iter().map(|p| &p.model)).cloned().collect()
});

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Not on this computer, or only partly.
    Available,
    Downloading,
    Verifying,
    Installed,
    Failed,
}

#[derive(Debug, Serialize)]
pub struct Listing {
    #[serde(flatten)]
    pub model: &'static Model,
    pub url: String,
    pub status: Status,
    /// Bytes on this computer. A stopped download continues from here.
    pub downloaded: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The app carries this model, so using it needs no download. It is used only after the person asks.
    pub bundled: bool,
}

struct Job {
    status: Mutex<(Status, Option<String>)>,
    downloaded: AtomicU64,
    stop: CancellationToken,
    /// Cancelled when the task has let go of its files.
    ended: CancellationToken,
}

pub struct Models {
    dir: PathBuf,
    source: String,
    catalogue: &'static [Model],
    http: reqwest::Client,
    jobs: Mutex<HashMap<&'static str, Arc<Job>>>,
    /// The folder of models carried in the app, when this copy of Models looks there.
    bundled: Mutex<Option<PathBuf>>,
    /// Bundled files already checked against their checksum, by path, size and change time.
    checked: Mutex<Checked>,
}

/// The name of a model's file on its download server. TinyASR packs are kept in a folder of their own.
fn remote_name(model: &Model) -> &str {
    model.file.strip_prefix("tinyasr/").unwrap_or(model.file)
}

/// Bundled files already checked against their checksum, by path, with the size and change time they had.
type Checked = HashMap<PathBuf, (u64, Option<std::time::SystemTime>, bool)>;

/// The folder of models that the app carries, told by the desktop app before the server starts.
fn carried() -> &'static RwLock<Option<PathBuf>> {
    static CARRIED: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();
    CARRIED.get_or_init(Default::default)
}

/// Tells speech where the app keeps the models it carries. Nothing is read until a model is listed.
pub fn use_bundled_models(dir: PathBuf) {
    *carried().write().expect("bundled models") = Some(dir);
}

/// The speech model the app carries: the smallest one that hears every language, because the language
/// is "auto" unless a person chooses one, and an English model is refused then.
pub const BUNDLED: &str = "tiny";

/// The name of the file that says which bundled models the person chose to use.
const CONSENT: &str = "bundled-use";

/// Attempts in a row that bring no new bytes before a download gives up.
const ATTEMPTS: u32 = 5;

impl Models {
    pub fn new(dir: impl Into<PathBuf>) -> Arc<Self> {
        Self::from_source(dir, &CATALOGUE, SOURCE)
    }

    pub fn from_source(dir: impl Into<PathBuf>, catalogue: &'static [Model], source: &str) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .user_agent("Mercury")
            // Compressed transfer would break resuming. Each redirect is checked before it is followed.
            .no_gzip()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(45))
            .build()
            .expect("http client");
        let bundled = carried().read().expect("bundled models").clone();
        Arc::new(Self {
            dir: dir.into(),
            source: source.into(),
            catalogue,
            http,
            jobs: Mutex::default(),
            bundled: Mutex::new(bundled),
            checked: Mutex::default(),
        })
    }

    fn model(&self, id: &str) -> Result<&'static Model> {
        self.catalogue.iter().find(|m| m.id == id).ok_or_else(|| Error::Missing("This speech model does not exist.".into()))
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where a model's files are downloaded from. TinyASR packs come from their own pinned repository,
    /// unless a test points every download at its own server.
    fn source(&self, model: &Model) -> &str {
        if crate::tinyasr::is_pack(model.id) && self.source == SOURCE {
            crate::tinyasr::SOURCE
        } else {
            &self.source
        }
    }

    fn file(&self, model: &Model) -> PathBuf {
        self.dir.join(model.file)
    }

    fn part(&self, model: &Model) -> PathBuf {
        self.dir.join(format!("{}.part", model.file))
    }

    /// Looks in another folder for the models the app carries. For tests.
    pub fn look_for_bundled_in(&self, dir: Option<PathBuf>) {
        *self.bundled.lock().expect("bundled") = dir;
        self.checked.lock().expect("checked").clear();
    }

    /// A model downloaded by the person, whole.
    fn downloaded(&self, model: &Model) -> bool {
        size(&self.file(model)) == model.bytes && self.shared_present(model)
    }

    /// A TinyASR pack also needs the shared voice detection and language identification files.
    fn shared_present(&self, model: &Model) -> bool {
        !crate::tinyasr::is_pack(model.id)
            || crate::tinyasr::SHARED.iter().all(|s| size(&crate::tinyasr::folder(self).join(s.file)) == s.bytes)
    }

    /// The bundled file of a model, when the app carries it and it matches its published size and checksum.
    fn bundled_file(&self, model: &Model) -> Option<PathBuf> {
        let path = self.bundled.lock().expect("bundled").as_ref()?.join(model.file);
        let meta = fs::metadata(&path).ok()?;
        if meta.len() != model.bytes {
            return None;
        }
        let stamp = (meta.len(), meta.modified().ok());
        if let Some((len, changed, ok)) = self.checked.lock().expect("checked").get(&path)
            && (*len, *changed) == stamp
        {
            return ok.then_some(path);
        }
        let ok = checksum(&path, &CancellationToken::new()).is_ok_and(|sum| sum == model.sha256);
        self.checked.lock().expect("checked").insert(path.clone(), (stamp.0, stamp.1, ok));
        ok.then_some(path)
    }

    fn consent_file(&self) -> PathBuf {
        self.dir.join(CONSENT)
    }

    /// Whether the person chose to use the bundled model. Being carried in the app is not a choice.
    fn agreed(&self, model: &Model) -> bool {
        fs::read_to_string(self.consent_file()).is_ok_and(|text| text.lines().any(|line| line.trim() == model.id))
    }

    fn record(&self, model: &Model, agreed: bool) -> Result<()> {
        let mut ids: Vec<String> = fs::read_to_string(self.consent_file())
            .unwrap_or_default()
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty() && line != model.id)
            .collect();
        if agreed {
            ids.push(model.id.into());
        }
        fs::create_dir_all(&self.dir).map_err(|e| Error::io("The choice could not be saved", e))?;
        let text = ids.iter().map(|id| format!("{id}\n")).collect::<String>();
        fs::write(self.consent_file(), text).map_err(|e| Error::io("The choice could not be saved", e))
    }

    fn installed(&self, model: &Model) -> bool {
        self.downloaded(model) || (self.agreed(model) && self.bundled_file(model).is_some())
    }

    pub fn list(&self) -> Vec<Listing> {
        self.catalogue.iter().map(|model| self.listing(model)).collect()
    }

    fn listing(&self, model: &'static Model) -> Listing {
        let job = self.jobs.lock().expect("jobs").get(model.id).cloned();
        let (mut status, mut error) = job.as_ref().map_or((Status::Available, None), |j| j.status.lock().expect("status").clone());
        let bundled = !self.downloaded(model) && self.bundled_file(model).is_some();
        let downloaded = if self.installed(model) {
            (status, error) = (Status::Installed, None);
            model.bytes
        } else if let Some(job) = job.filter(|_| matches!(status, Status::Downloading | Status::Verifying)) {
            job.downloaded.load(Ordering::Relaxed)
        } else {
            size(&self.part(model))
        };
        Listing { model, url: format!("{}{}", self.source(model), remote_name(model)), status, downloaded, error, bundled }
    }

    pub fn english_only(&self, id: &str) -> bool {
        self.model(id).is_ok_and(|model| model.english_only)
    }

    /// The file of an installed model.
    pub fn path(&self, id: &str) -> Result<PathBuf> {
        let model = self.model(id)?;
        if self.downloaded(model) {
            return Ok(self.file(model));
        }
        if self.agreed(model)
            && let Some(path) = self.bundled_file(model)
        {
            return Ok(path);
        }
        Err(Error::Conflict(format!("Download {} first.", model.name)))
    }

    /// The model asked for, or the best one installed. An English model never hears another language, because it would
    /// write down English words nobody said.
    pub fn choose(&self, id: Option<&str>, language: &str) -> Result<String> {
        let foreign = !matches!(language, "en" | "auto");
        if let Some(id) = id {
            self.path(id)?;
            let model = self.model(id)?;
            if foreign && model.english_only {
                return Err(Error::Conflict(format!("{} only knows English. Choose another speech model.", model.name)));
            }
            return Ok(id.into());
        }
        let best = |many: bool| self.catalogue.iter().find(|m| self.installed(m) && !(many && m.english_only));
        // Only a model for several languages can tell which one is spoken.
        let model = if language == "en" { best(false) } else { best(true).or_else(|| best(false)) };
        match model {
            None => Err(Error::Conflict("Download a speech model first.".into())),
            Some(model) if foreign && model.english_only => {
                Err(Error::Conflict("Download a speech model that knows this language first.".into()))
            }
            Some(model) => Ok(model.id.into()),
        }
    }

    /// Starts or continues a download in the background. Only ever called because the person asked.
    /// A model the app carries is not downloaded: asking for it records that the person wants to use it.
    pub fn download(self: &Arc<Self>, id: &str) -> Result<Listing> {
        let model = self.model(id)?;
        if self.installed(model) {
            return Ok(self.listing(model));
        }
        if !self.downloaded(model) && self.bundled_file(model).is_some() {
            self.record(model, true)?;
            return Ok(self.listing(model));
        }
        let mut jobs = self.jobs.lock().expect("jobs");
        if let Some(job) = jobs.get(model.id).filter(|j| !j.ended.is_cancelled()) {
            if job.stop.is_cancelled() {
                return Err(Error::Conflict("The last download is still stopping. Try again in a moment.".into()));
            }
        } else {
            let job = Arc::new(Job {
                status: Mutex::new((Status::Downloading, None)),
                downloaded: AtomicU64::new(size(&self.part(model))),
                stop: CancellationToken::new(),
                ended: CancellationToken::new(),
            });
            jobs.insert(model.id, job.clone());
            let models = self.clone();
            tokio::spawn(async move {
                let _ended = job.ended.clone().drop_guard();
                let result = tokio::select! {
                    result = models.fetch(model, &job) => result,
                    () = job.stop.cancelled() => Err(Error::Cancelled),
                };
                *job.status.lock().expect("status") = match result {
                    Ok(()) => (Status::Installed, None),
                    Err(Error::Cancelled) => (Status::Available, None),
                    Err(error) => {
                        tracing::warn!("speech model {}: {error}", model.id);
                        (Status::Failed, Some(error.to_string()))
                    }
                };
            });
        }
        drop(jobs);
        Ok(self.listing(model))
    }

    /// Stops a download. What has arrived is kept, so it can continue later.
    pub async fn cancel(&self, id: &str) -> Result<Listing> {
        let model = self.model(id)?;
        let job = self.jobs.lock().expect("jobs").get(model.id).cloned();
        if let Some(job) = job {
            job.stop.cancel();
            job.ended.cancelled().await;
        }
        Ok(self.listing(model))
    }

    /// Removes a model and anything left of its download.
    pub async fn delete(&self, id: &str) -> Result<Listing> {
        let model = self.model(id)?;
        self.cancel(id).await?;
        self.jobs.lock().expect("jobs").remove(model.id);
        if crate::tinyasr::is_pack(model.id) {
            // Held while shared files are written, so a pack being downloaded keeps them.
            let _shared = self.lock_shared().await?;
            let busy = |m: &Model| {
                self.jobs
                    .lock()
                    .expect("jobs")
                    .get(m.id)
                    .is_some_and(|j| matches!(*j.status.lock().expect("status"), (Status::Downloading | Status::Verifying, _)))
            };
            let others = self
                .catalogue
                .iter()
                .any(|m| m.id != model.id && crate::tinyasr::is_pack(m.id) && (size(&self.file(m)) == m.bytes || busy(m)));
            if !others {
                for shared in crate::tinyasr::SHARED {
                    let folder = crate::tinyasr::folder(self);
                    let _ = fs::remove_file(folder.join(format!("{}.part", shared.file)));
                    let _ = fs::remove_file(folder.join(shared.file));
                }
            }
        }
        // Deleting a bundled model withdraws the choice to use it. The file in the app stays, unused.
        if self.agreed(model) {
            self.record(model, false)?;
        }
        for path in [self.file(model), self.part(model)] {
            match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Error::io("The model could not be deleted", e));
                }
                _ => {}
            }
        }
        Ok(self.listing(model))
    }

    async fn fetch(&self, model: &'static Model, job: &Arc<Job>) -> Result<()> {
        fs::create_dir_all(&self.dir).map_err(|e| Error::io("The model folder could not be created", e))?;
        if let Some(parent) = self.file(model).parent() {
            fs::create_dir_all(parent).map_err(|e| Error::io("The model folder could not be created", e))?;
        }
        let part = self.part(model);
        let write = |e| Error::io("The model could not be saved", e);
        let file = fs::OpenOptions::new().create(true).append(true).open(&part).map_err(write)?;
        // Held until the download ends. Another Mercury process may share this folder.
        // The check of a download that was just stopped lets go of it a moment later.
        let started = Instant::now();
        while file.try_lock().is_err() {
            if started.elapsed() > Duration::from_secs(3) {
                return Err(Error::Conflict("Another Mercury window is already downloading this model.".into()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // Another downloader may have finished while this one waited. The file opened here is then the installed
        // model itself, and downloading again would truncate it.
        if self.installed(model) {
            return Ok(());
        }
        // A pack whose file is in place is not "installed" while a shared file is missing. If the partial file
        // opened here was moved into place meanwhile, it is that pack file, so only the shared files are fetched.
        if !part.exists() && size(&self.file(model)) == model.bytes {
            if crate::tinyasr::is_pack(model.id) {
                let _shared = self.lock_shared().await?;
                self.fetch_shared(job).await?;
            }
            return Ok(());
        }
        let mut failures = 0;
        loop {
            let from = size(&part);
            job.downloaded.store(from, Ordering::Relaxed);
            if from == model.bytes {
                break;
            }
            if from > model.bytes {
                file.set_len(0).map_err(write)?;
                continue;
            }
            let error = match self.transfer(model, from, &file, job).await {
                Ok(()) => continue,
                Err(error @ Error::Failed(_)) => return Err(error),
                Err(error) => error,
            };
            failures = if size(&part) > from { 1 } else { failures + 1 };
            if failures >= ATTEMPTS {
                return Err(error);
            }
            tokio::time::sleep(Duration::from_millis(250 << failures)).await;
        }
        *job.status.lock().expect("status") = (Status::Verifying, None);
        let (path, stop) = (part.clone(), job.stop.clone());
        let sum = tokio::task::spawn_blocking(move || {
            file.sync_all().map_err(write)?;
            checksum(&path, &stop)
        });
        if sum.await.map_err(|e| Error::io("The model could not be checked", e))?? != model.sha256 {
            let _ = fs::remove_file(&part);
            return Err(Error::Failed(
                "The downloaded file did not match its published checksum, so it was deleted. Try again.".into(),
            ));
        }
        if crate::tinyasr::is_pack(model.id) {
            // Held until the pack is in place, so deleting another pack cannot take the shared files away meanwhile.
            let _shared = self.lock_shared().await?;
            self.fetch_shared(job).await?;
            return fs::rename(&part, self.file(model)).map_err(write);
        }
        fs::rename(&part, self.file(model)).map_err(write)
    }

    /// One writer at a time for the TinyASR files every pack shares, across downloads, deletions and processes.
    async fn lock_shared(&self) -> Result<fs::File> {
        let folder = crate::tinyasr::folder(self);
        fs::create_dir_all(&folder).map_err(|e| Error::io("The model folder could not be created", e))?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(".shared.lock"))
            .map_err(|e| Error::io("The model folder could not be locked", e))?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(fs::TryLockError::WouldBlock) => tokio::time::sleep(Duration::from_millis(50)).await,
                Err(fs::TryLockError::Error(e)) => return Err(Error::io("The model folder could not be locked", e)),
            }
        }
    }

    /// Downloads the TinyASR files every pack shares, skipping those already here and checked.
    async fn fetch_shared(&self, job: &Arc<Job>) -> Result<()> {
        let folder = crate::tinyasr::folder(self);
        fs::create_dir_all(&folder).map_err(|e| Error::io("The model folder could not be created", e))?;
        let source = if self.source == SOURCE { crate::tinyasr::SOURCE } else { &self.source };
        for shared in crate::tinyasr::SHARED {
            let path = folder.join(shared.file);
            let stop = job.stop.clone();
            let checked = path.clone();
            let ok = size(&path) == shared.bytes
                && tokio::task::spawn_blocking(move || checksum(&checked, &stop))
                    .await
                    .map_err(|e| Error::io("The model could not be checked", e))?
                    .is_ok_and(|sum| sum == shared.sha256);
            if ok {
                continue;
            }
            // Written under its own name, then moved into place, so a reader never sees half a file.
            let part = folder.join(format!("{}.part", shared.file));
            let _ = fs::remove_file(&part);
            let write = |e| Error::io("The model could not be saved", e);
            let mut response = self.request_file(source, shared.file, 0).await?;
            if response.status() != StatusCode::OK {
                return Err(Error::Remote(format!("The download server answered {}.", response.status())));
            }
            let mut bytes = vec![];
            while let Some(chunk) = response.chunk().await.map_err(|_| Error::Remote("The download was interrupted.".into()))? {
                if job.stop.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                bytes.extend_from_slice(&chunk);
                if bytes.len() as u64 > shared.bytes {
                    return Err(Error::Failed("The download server sent more than the published file.".into()));
                }
            }
            fs::write(&part, &bytes).map_err(write)?;
            let sum: String = ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect();
            if bytes.len() as u64 != shared.bytes || sum != shared.sha256 {
                let _ = fs::remove_file(&part);
                return Err(Error::Failed(
                    "The downloaded file did not match its published checksum, so it was deleted. Try again.".into(),
                ));
            }
            fs::rename(&part, &path).map_err(write)?;
        }
        Ok(())
    }

    async fn transfer(&self, model: &Model, from: u64, mut file: &fs::File, job: &Job) -> Result<()> {
        let write = |e| Error::io("The model could not be saved", e);
        let mut response = self.request(model, from).await?;
        let resumed = response.status() == StatusCode::PARTIAL_CONTENT
            && response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with(&format!("bytes {from}-")));
        if !resumed {
            let status = response.status();
            // The server sent the whole file, or cannot continue from here.
            if matches!(status, StatusCode::OK | StatusCode::RANGE_NOT_SATISFIABLE) {
                file.set_len(0).map_err(write)?;
            }
            if status != StatusCode::OK {
                return Err(Error::Remote(format!("The download server answered {status}.")));
            }
        }
        let mut at = if resumed { from } else { 0 };
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| Error::Remote("The download was interrupted. Check your connection and try again.".into()))?
        {
            at += chunk.len() as u64;
            if at > model.bytes {
                file.set_len(0).map_err(write)?;
                return Err(Error::Failed("The download server sent a different file than the one published.".into()));
            }
            file.write_all(&chunk).map_err(write)?;
            job.downloaded.store(at, Ordering::Relaxed);
        }
        if at == model.bytes { Ok(()) } else { Err(Error::Remote("The download server closed the connection early.".into())) }
    }

    async fn request(&self, model: &Model, from: u64) -> Result<Response> {
        self.request_file(self.source(model), remote_name(model), from).await
    }

    async fn request_file(&self, source: &str, name: &str, from: u64) -> Result<Response> {
        let unreachable = || Error::Remote("The download server could not be reached. Check your connection.".into());
        let local = source.starts_with("http://127.0.0.1:");
        let mut url = Url::parse(source).and_then(|u| u.join(name)).map_err(|_| unreachable())?;
        for _ in 0..6 {
            guard::net::validate_outbound_url_ssrf(url.as_str(), local).await.map_err(Error::Remote)?;
            let mut request = self.http.get(url.clone());
            if from > 0 {
                request = request.header(header::RANGE, format!("bytes={from}-"));
            }
            let response = request.send().await.map_err(|_| unreachable())?;
            if !response.status().is_redirection() {
                return Ok(response);
            }
            let next = response.headers().get(header::LOCATION).and_then(|v| v.to_str().ok());
            url = next.and_then(|n| url.join(n).ok()).ok_or_else(unreachable)?;
        }
        Err(Error::Remote("The download server redirected too many times.".into()))
    }
}

fn size(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

fn checksum(path: &Path, stop: &CancellationToken) -> Result<String> {
    let read = |e| Error::io("The model could not be checked", e);
    let mut file = fs::File::open(path).map_err(read)?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0; 1 << 20];
    loop {
        let count = file.read(&mut buffer).map_err(read)?;
        if count == 0 {
            return Ok(sum.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect());
        }
        if stop.is_cancelled() {
            return Err(Error::Cancelled);
        }
        sum.update(&buffer[..count]);
    }
}
