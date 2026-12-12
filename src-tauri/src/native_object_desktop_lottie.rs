//! One-file desktop publication for the native Lottie job (#2357).
//!
//! The job stages `animation.json` in a private 0700 directory under the app staging root.
//! Only `publish` touches the user-chosen destination, by rename (or by a sibling temporary
//! and rename when the staging root is on another volume). Nothing is claimed on Drop:
//! the job calls `cleanup` and retains the debt when it fails.
//!
//! A `frameRange` is read in batches of one Motion batch (32 frames), as a PNG sequence is: each
//! batch is one main-thread callback with one owner borrow, and Motion is finalized between
//! them. The frames read so far live in memory only, so an abandoned range leaves nothing behind.
use crate::application_mcp::ApplicationMcp;
use crate::native_application_contract::{host_error, HostResult};
use crate::native_application_viewport::{self as viewport_host, NativeViewportConsumer};
use crate::native_dispatch::NativeObjectHost;
use crate::native_object_desktop_export::{
    receipt, with_export_consumer, AdmittedExport, ObjectExportConsumer, ObjectExportFormat,
    ObjectExportReceipt, ObjectExportRequest, MAX_PNG_BYTES, OUTPUT_HANDLE,
};
use native_engine::{
    compositor::Compositor,
    desktop_viewport::{DesktopViewportHost, SurfacePort},
    export_job::{
        ExportArtifact, LottieCarry, ObjectHostExportOutcome, StagedArtifactPort,
        MAX_OBJECT_EXPORT_FRAMES,
    },
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::Manager;

/// The engine job's only artifact name; any other name or manifest is refused here.
const OBJECT_LOTTIE_FILE_NAME: &str = "animation.json";

impl ObjectExportFormat {
    /// A Lottie file holds every drawing of its range, and a Rive budget bounds every byte sent to
    /// the editor; a PNG or SVG budget is one frame's.
    pub(super) fn maximum_bytes(self) -> usize {
        match self {
            Self::Lottie => NativeObjectHost::MAX_LOTTIE_EXPORT_BYTES,
            Self::Rive => NativeObjectHost::MAX_RIVE_EXPORT_BYTES,
            Self::Png | Self::Svg => MAX_PNG_BYTES,
        }
    }
}

/// The frames of one single-borrow export: an explicit list, or the selector frame alone.
pub(super) fn requested_frames(request: &ObjectExportRequest) -> Vec<u32> {
    let single = || vec![request.frame];
    request.frames.clone().unwrap_or_else(single)
}

/// The stable reason a failed job attached to its error (`encoded_budget_exceeded`), if any.
pub(super) fn reason(details: Option<&serde_json::Value>) -> Option<String> {
    details?.get("reason")?.as_str().map(str::to_owned)
}

/// One owner borrow of a Lottie export: the batch of `range` (first and last frame) right after
/// the frames `carry` holds. The batch that ends the range publishes the user-chosen file.
pub(super) struct LottieBatch<'a> {
    consumer: ObjectExportConsumer<'a>,
    range: (u32, u32),
    carry: &'a mut LottieCarry,
}
impl LottieBatch<'_> {
    pub(super) fn run(self) -> Result<ObjectHostExportOutcome, String> {
        let ObjectExportConsumer {
            owner,
            selector,
            frames,
            request_id,
            output,
            maximum_encoded_bytes,
            include_shadow_guides,
            destination,
            staging_root,
            ..
        } = self.consumer;
        let mut port = LottieFilePort::new(staging_root, OUTPUT_HANDLE.into(), destination);
        owner.export_pinned_object_lottie(
            &selector,
            &frames,
            self.range,
            self.carry,
            request_id,
            OUTPUT_HANDLE.into(),
            output,
            maximum_encoded_bytes,
            include_shadow_guides,
            &mut port,
        )
    }
}
impl NativeViewportConsumer for LottieBatch<'_> {
    type Output = ObjectHostExportOutcome;
    fn consume<P: SurfacePort>(
        self,
        _: &mut Compositor,
        _: &mut DesktopViewportHost<P>,
    ) -> Result<Self::Output, String> {
        self.run()
    }
}

/// An explicit frame list is its own whole range: one job in one borrow.
pub(super) fn run(consumer: ObjectExportConsumer<'_>) -> Result<ObjectHostExportOutcome, String> {
    let ends = |frames: &[u32]| Some((*frames.first()?, *frames.last()?));
    let range =
        ends(consumer.frames.as_slice()).ok_or("native Lottie export frames are missing")?;
    let carry = &mut LottieCarry::default();
    LottieBatch {
        consumer,
        range,
        carry,
    }
    .run()
}

/// The next batch of the admitted `frameRange`. Test and production use this same step; `target`
/// lends one bounded original-owner borrow. A `running` receipt means more batches remain.
pub(super) fn step(
    state: &ApplicationMcp,
    admitted: &AdmittedExport,
    staging_root: PathBuf,
    carry: &mut LottieCarry,
    target: impl FnOnce(LottieBatch<'_>) -> HostResult<ObjectHostExportOutcome>,
) -> HostResult<ObjectExportReceipt> {
    let range = admitted
        .request
        .frame_range
        .ok_or_else(|| host_error("invalid_request", "native Lottie range missing"))?;
    let first = range.start.saturating_add(carry.read() as u32);
    let last = range
        .end
        .min(first.saturating_add(MAX_OBJECT_EXPORT_FRAMES as u32 - 1));
    let outcome = with_export_consumer(
        state,
        admitted,
        staging_root,
        first,
        (first..=last).collect(),
        admitted.request.request_id.clone(),
        |consumer| {
            target(LottieBatch {
                consumer,
                range: (range.start, range.end),
                carry,
            })
        },
    )?;
    receipt(&admitted.request, outcome)
}

/// Drives the batches of a `frameRange` as the PNG sequence driver does: one bounded main-thread
/// callback per batch, Motion sealed or completed after each, and one retry of a batch that was
/// refused before the Motion values it needed were finalized.
pub(super) async fn drive(
    app: &tauri::AppHandle,
    admitted: Arc<AdmittedExport>,
    staging_root: PathBuf,
) -> HostResult<ObjectExportReceipt> {
    let unavailable = |message: String| host_error("unavailable", message);
    let carry = Arc::new(Mutex::new(LottieCarry::default()));
    loop {
        let mut settled = None;
        for attempt in 0..2 {
            let (app_for_main, for_main) = (app.clone(), Arc::clone(&admitted));
            let (staging, held) = (staging_root.clone(), Arc::clone(&carry));
            let (result, completion, ready) = viewport_host::on_main_thread(app, move || {
                let state = app_for_main.state::<ApplicationMcp>();
                let mut carry = held
                    .lock()
                    .map_err(|_| host_error("unavailable", "native Lottie range lock poisoned"))?;
                let result = step(&state, &for_main, staging, &mut carry, |batch| {
                    viewport_host::with_object_target(
                        &app_for_main,
                        &for_main.request.instance_id,
                        for_main.request.lifecycle_generation,
                        for_main.mapping,
                        batch,
                    )
                });
                // All original authority/GPU borrows have ended before completion.
                let ready = state
                    .seal_object_motion_diagnostics()
                    .map_err(unavailable)?;
                let completion = state.spawn_object_motion_completion(&app_for_main);
                Ok((result, completion, ready))
            })
            .await?;
            if result.is_err() && ready == Some(true) && attempt == 0 {
                continue;
            }
            if let Some((receiver, false)) = completion {
                let finalized = receiver
                    .await
                    .map_err(|_| unavailable("native Motion completion was cancelled".into()))?
                    .map_err(unavailable)?;
                if result.is_err() && finalized && attempt == 0 {
                    continue;
                }
            }
            settled = Some(result?);
            break;
        }
        let receipt =
            settled.ok_or_else(|| unavailable("native Lottie range fallback exhausted".into()))?;
        if receipt.status != "running" {
            return Ok(receipt);
        }
        // A new await schedules the next bounded callback; no native/GPU borrow survives.
    }
}

struct Stage {
    job_id: String,
    directory: PathBuf,
    written: bool,
    failed_write: bool,
    sibling: Option<PathBuf>,
}

pub(super) struct LottieFilePort {
    root: PathBuf,
    handle: String,
    destination: PathBuf,
    stage: Option<Stage>,
    published: bool,
}

impl LottieFilePort {
    pub(super) fn new(root: PathBuf, handle: String, destination: PathBuf) -> Self {
        Self {
            root,
            handle,
            destination,
            stage: None,
            published: false,
        }
    }
    fn stage(&mut self, job_id: &str) -> Result<&mut Stage, String> {
        match self.stage.as_mut() {
            Some(stage) if stage.job_id == job_id => Ok(stage),
            _ => Err("native Lottie staging has not begun for this job".into()),
        }
    }
}

/// The destination is either absent or the regular file the save dialog confirmed.
fn replaceable(destination: &Path) -> Result<(), String> {
    match fs::symlink_metadata(destination) {
        Ok(found) if found.is_file() => Ok(()),
        Ok(_) => Err("native Lottie destination is not a regular file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

impl StagedArtifactPort for LottieFilePort {
    fn begin_staging(&mut self, job_id: &str, target: &str) -> Result<(), String> {
        if target != self.handle {
            return Err("object artifact target is not bound".into());
        }
        if job_id.is_empty() || self.stage.is_some() || self.published {
            return Err("native Lottie staging already began".into());
        }
        replaceable(&self.destination)?;
        fs::create_dir_all(&self.root).map_err(|error| error.to_string())?;
        let directory = self
            .root
            .join(format!(".nemo-native-stage-{}", uuid::Uuid::new_v4()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(&directory)
            .map_err(|error| error.to_string())?;
        self.stage = Some(Stage {
            job_id: job_id.into(),
            directory,
            written: false,
            failed_write: false,
            sibling: None,
        });
        Ok(())
    }

    fn write_frame(&mut self, job_id: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        if name != OBJECT_LOTTIE_FILE_NAME {
            return Err("invalid native Lottie artifact name".into());
        }
        let stage = self.stage(job_id)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(stage.directory.join(name))
            .map_err(|error| error.to_string())?;
        // Retain even a partial write so explicit cleanup removes it.
        stage.written = true;
        if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            stage.failed_write = true;
            return Err(error.to_string());
        }
        Ok(())
    }

    fn publish(
        &mut self,
        job_id: &str,
        target: &str,
        files: &[String],
    ) -> Result<ExportArtifact, String> {
        if target != self.handle {
            return Err("object artifact target is not bound".into());
        }
        let destination = self.destination.clone();
        let stage = self.stage(job_id)?;
        if !stage.written
            || stage.failed_write
            || files.len() != 1
            || files[0] != OBJECT_LOTTIE_FILE_NAME
        {
            return Err("native Lottie manifest does not match the staged file".into());
        }
        let staged = stage.directory.join(OBJECT_LOTTIE_FILE_NAME);
        if !fs::symlink_metadata(&staged)
            .map_err(|error| error.to_string())?
            .is_file()
        {
            return Err("native Lottie staged file identity changed".into());
        }
        replaceable(&destination)?;
        if fs::rename(&staged, &destination).is_err() {
            // Another volume: copy beside the destination, then replace it in one rename.
            let parent = destination
                .parent()
                .ok_or("native Lottie destination has no parent")?;
            let sibling = parent.join(format!(".nemo-native-lottie-{}.tmp", uuid::Uuid::new_v4()));
            stage.sibling = Some(sibling.clone());
            fs::copy(&staged, &sibling).map_err(|error| error.to_string())?;
            fs::rename(&sibling, &destination).map_err(|error| error.to_string())?;
            stage.sibling = None;
        }
        self.published = true;
        // The job does not call `cleanup` after a committed publish, so the private stage is
        // removed here (after a cross-volume copy it still holds the staged file). A removal
        // failure cannot unpublish the artifact: the stage stays retained, so a later explicit
        // `cleanup` retries and reports it. The desktop ports keep no log of their own.
        let _ = self.cleanup(job_id);
        Ok(ExportArtifact {
            target: target.into(),
            files: files.to_vec(),
        })
    }

    fn cleanup(&mut self, job_id: &str) -> Result<(), String> {
        let Some(stage) = self.stage.as_ref() else {
            return Ok(());
        };
        if stage.job_id != job_id {
            return Err("native Lottie staging has not begun for this job".into());
        }
        let absent = |result: std::io::Result<()>| match result {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        };
        if let Some(sibling) = &stage.sibling {
            absent(fs::remove_file(sibling))?;
        }
        absent(fs::remove_file(
            stage.directory.join(OBJECT_LOTTIE_FILE_NAME),
        ))?;
        absent(fs::remove_dir(&stage.directory))?;
        self.stage = None;
        Ok(())
    }
}

#[cfg(test)]
#[path = "native_object_lottie_desktop_range_tests.rs"]
mod range_tests;
#[cfg(test)]
#[path = "native_object_desktop_lottie_tests.rs"]
mod tests;
