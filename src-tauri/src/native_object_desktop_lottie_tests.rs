//! Filesystem behaviour of the one-file Lottie port. Run with `cargo test native_object_lottie`.
use super::{LottieFilePort, OBJECT_LOTTIE_FILE_NAME};
use native_engine::export_job::StagedArtifactPort;
use std::{fs, path::PathBuf};

const HANDLE: &str = "object-output";

fn sandbox(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "nemo-native-lottie-{label}-{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(path.join("stage")).unwrap();
    fs::create_dir_all(path.join("out")).unwrap();
    path
}
fn port(sandbox: &PathBuf, name: &str) -> LottieFilePort {
    LottieFilePort::new(
        sandbox.join("stage"),
        HANDLE.into(),
        sandbox.join("out").join(name),
    )
}
fn staged_entries(sandbox: &PathBuf) -> usize {
    fs::read_dir(sandbox.join("stage")).unwrap().count()
}
fn manifest() -> Vec<String> {
    vec![OBJECT_LOTTIE_FILE_NAME.to_owned()]
}

#[test]
fn native_object_lottie_port_publishes_one_file_and_replaces_a_confirmed_one() {
    let sandbox = sandbox("publish");
    let destination = sandbox.join("out").join("walk.json");
    for (job, bytes) in [("job-1", &b"{\"v\":1}"[..]), ("job-2", &b"{\"v\":2}"[..])] {
        // The second pass replaces the file the first pass published.
        let mut port = port(&sandbox, "walk.json");
        port.begin_staging(job, HANDLE).unwrap();
        port.write_frame(job, OBJECT_LOTTIE_FILE_NAME, bytes)
            .unwrap();
        assert_eq!(staged_entries(&sandbox), 1);
        let artifact = port.publish(job, HANDLE, &manifest()).unwrap();
        assert_eq!(
            (artifact.target.as_str(), artifact.files),
            (HANDLE, manifest())
        );
        // Publication itself leaves no private stage behind; the job never calls cleanup here.
        assert_eq!(staged_entries(&sandbox), 0);
        assert_eq!(fs::read(&destination).unwrap(), bytes);
        port.cleanup(job).unwrap();
        assert!(port.begin_staging(job, HANDLE).is_err());
    }
    assert_eq!(fs::read_dir(sandbox.join("out")).unwrap().count(), 1);
    fs::remove_dir_all(sandbox).unwrap();
}

#[test]
fn native_object_lottie_port_refuses_foreign_targets_names_manifests_and_directories() {
    let sandbox = sandbox("refuse");
    let mut port = port(&sandbox, "walk.json");
    assert!(port.begin_staging("job", "other-output").is_err());
    assert!(port
        .write_frame("job", OBJECT_LOTTIE_FILE_NAME, b"{}")
        .is_err());
    port.begin_staging("job", HANDLE).unwrap();
    assert!(port.begin_staging("job", HANDLE).is_err());
    assert!(port.write_frame("job", "frame_0001.svg", b"{}").is_err());
    assert!(port
        .write_frame("other", OBJECT_LOTTIE_FILE_NAME, b"{}")
        .is_err());
    // Nothing is staged yet, so no manifest can be published.
    assert!(port.publish("job", HANDLE, &manifest()).is_err());
    port.write_frame("job", OBJECT_LOTTIE_FILE_NAME, b"{}")
        .unwrap();
    assert!(port
        .write_frame("job", OBJECT_LOTTIE_FILE_NAME, b"{}")
        .is_err());
    assert!(port.publish("job", "other-output", &manifest()).is_err());
    assert!(port.publish("job", HANDLE, &[]).is_err());
    assert!(port
        .publish("job", HANDLE, &["frame_0001.svg".to_owned()])
        .is_err());
    assert!(!sandbox.join("out").join("walk.json").exists());
    port.cleanup("job").unwrap();
    assert_eq!(staged_entries(&sandbox), 0);

    // A directory at the destination is never replaced, at admission or at publication.
    fs::create_dir(sandbox.join("out").join("folder.json")).unwrap();
    let mut blocked = self::port(&sandbox, "folder.json");
    assert!(blocked.begin_staging("job", HANDLE).is_err());
    assert_eq!(staged_entries(&sandbox), 0);
    let mut raced = self::port(&sandbox, "late.json");
    raced.begin_staging("job", HANDLE).unwrap();
    raced
        .write_frame("job", OBJECT_LOTTIE_FILE_NAME, b"{}")
        .unwrap();
    fs::create_dir(sandbox.join("out").join("late.json")).unwrap();
    assert!(raced.publish("job", HANDLE, &manifest()).is_err());
    raced.cleanup("job").unwrap();
    assert!(sandbox.join("out").join("late.json").is_dir());
    assert_eq!(staged_entries(&sandbox), 0);
    fs::remove_dir_all(sandbox).unwrap();
}
