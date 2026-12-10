//! One-file desktop publication for the native Lottie job (#2357).
//!
//! The job stages `animation.json` in a private 0700 directory under the app staging root.
//! Only `publish` touches the user-chosen destination, by rename (or by a sibling temporary
//! and rename when the staging root is on another volume). Nothing is claimed on Drop:
//! the job calls `cleanup` and retains the debt when it fails.
use crate::native_dispatch::NativeObjectHost;
use crate::native_object_desktop_export::{
    ObjectExportConsumer, ObjectExportFormat, ObjectExportRequest, MAX_PNG_BYTES, OUTPUT_HANDLE,
};
use native_engine::export_job::{
    ExportArtifact, ObjectHostExportOutcome, StagedArtifactPort, MAX_OBJECT_EXPORT_FRAMES,
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

/// The engine job's only artifact name; any other name or manifest is refused here.
const OBJECT_LOTTIE_FILE_NAME: &str = "animation.json";

impl ObjectExportFormat {
    /// A Lottie file holds every drawing of its range; a PNG or SVG budget is one frame's.
    pub(super) fn maximum_bytes(self) -> usize {
        if self == Self::Lottie {
            NativeObjectHost::MAX_LOTTIE_EXPORT_BYTES
        } else {
            MAX_PNG_BYTES
        }
    }
    /// Frames one owner borrow may read: a whole Lottie range, or one bounded PNG/SVG batch.
    pub(super) fn maximum_frames(self) -> usize {
        if self == Self::Lottie {
            NativeObjectHost::MAX_LOTTIE_EXPORT_FRAMES
        } else {
            MAX_OBJECT_EXPORT_FRAMES
        }
    }
}

/// The frames of one single-job export. Only a Lottie range arrives here with a `frameRange`:
/// a PNG range is a sequence of bounded children and is routed before this is asked.
pub(super) fn requested_frames(request: &ObjectExportRequest) -> Vec<u32> {
    match request.frame_range {
        Some(range) => (range.start..=range.end).collect(),
        None => request
            .frames
            .clone()
            .unwrap_or_else(|| vec![request.frame]),
    }
}

/// The stable reason a failed job attached to its error (`encoded_budget_exceeded`), if any.
pub(super) fn reason(details: Option<&serde_json::Value>) -> Option<String> {
    details?.get("reason")?.as_str().map(str::to_owned)
}

/// The Lottie consumer: one job over the admitted frames, published to the user-chosen file.
pub(super) fn run(consumer: ObjectExportConsumer<'_>) -> Result<ObjectHostExportOutcome, String> {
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
    } = consumer;
    let mut port = LottieFilePort::new(staging_root, OUTPUT_HANDLE.into(), destination);
    owner.export_pinned_object_lottie(
        &selector,
        &frames,
        request_id,
        OUTPUT_HANDLE.into(),
        output,
        maximum_encoded_bytes,
        include_shadow_guides,
        &mut port,
    )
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
