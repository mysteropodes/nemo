//! Version history parity controls: the base folder layout and 120-file
//! retention, exact Save As bytes, staged pre-restore backups and strict input.
use crate::application_mcp::ApplicationMcp;
use crate::native_object_bootstrap::{
    recovery_tests::{info, install, project_bytes, Scratch},
    version_history::{
        prune, settle_request, valid_history_key, write_request, write_snapshot, HISTORY_MAX,
    },
};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn history(scratch: &Scratch) -> std::path::PathBuf {
    scratch.0.join("history")
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn write(state: &ApplicationMcp, info: &Value, document: &str, staged: bool) -> String {
    json!({"apiVersion":2,"requestId":"history-write","instanceId":state.instance_id(),
        "documentId":document,"atRevision":info["contentRevision"],
        "documentSnapshotId":info["documentSnapshotId"],"historyKey":"scene-json-1a2b",
        "staged":staged})
    .to_string()
}

#[test]
fn a_snapshot_is_the_save_as_bytes_in_the_base_history_folder() {
    let scratch = Scratch::new();
    let state = ApplicationMcp::default();
    let opened = install(&state, &project_bytes(12));
    let document = opened["documentId"].as_str().unwrap().to_owned();
    let info = info(&state, &opened);
    let receipt = serde_json::to_value(
        write_request(
            &state,
            &history(&scratch),
            &write(&state, &info, &document, false),
            1_700_000_000_000,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(receipt["published"], true);
    assert_eq!(receipt["file"], "1700000000000.json");
    assert_eq!(receipt["savedAtMs"], 1_700_000_000_000u64);
    let expected = state
        .native_project_file_snapshot(&document, 0, info["documentSnapshotId"].as_str().unwrap())
        .unwrap()
        .unwrap();
    let dir = history(&scratch).join("scene-json-1a2b");
    assert_eq!(fs::read(dir.join("1700000000000.json")).unwrap(), expected);
    // A second tick in the same millisecond never overwrites the first.
    write_request(
        &state,
        &history(&scratch),
        &write(&state, &info, &document, false),
        1_700_000_000_000,
    )
    .unwrap();
    assert_eq!(names(&dir), ["1700000000000.json", "1700000000001.json"]);
}

#[test]
fn a_stale_pin_writes_nothing() {
    let scratch = Scratch::new();
    let state = ApplicationMcp::default();
    let opened = install(&state, &project_bytes(2));
    let document = opened["documentId"].as_str().unwrap().to_owned();
    let mut info = info(&state, &opened);
    info["contentRevision"] = json!(7);
    let receipt = serde_json::to_value(
        write_request(
            &state,
            &history(&scratch),
            &write(&state, &info, &document, false),
            5,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(receipt["published"], false);
    assert!(!history(&scratch).join("scene-json-1a2b").exists());
}

#[test]
fn retention_keeps_the_newest_120_like_the_base_app() {
    let scratch = Scratch::new();
    let root = history(&scratch);
    for at in 0..(HISTORY_MAX as u64 + 5) {
        write_snapshot(&root, "untitled-autosave", b"{}", 1_000 + at, false).unwrap();
    }
    let dir = root.join("untitled-autosave");
    let kept = names(&dir);
    assert_eq!(kept.len(), HISTORY_MAX);
    assert_eq!(kept.first().unwrap(), "1005.json");
    assert_eq!(kept.last().unwrap(), "1124.json");
    // Foreign files are neither counted nor removed.
    fs::write(dir.join("notes.txt"), b"x").unwrap();
    prune(&dir, 1).unwrap();
    assert_eq!(names(&dir), ["1124.json", "notes.txt"]);
}

#[test]
fn a_staged_backup_is_invisible_until_published_and_removable() {
    let scratch = Scratch::new();
    let state = ApplicationMcp::default();
    let opened = install(&state, &project_bytes(3));
    let document = opened["documentId"].as_str().unwrap().to_owned();
    let info = info(&state, &opened);
    let root = history(&scratch);
    let dir = root.join("scene-json-1a2b");
    let settle = |file: &str, keep: bool| {
        serde_json::to_value(
            settle_request(
                &state,
                &root,
                &json!({"apiVersion":2,"requestId":"history-settle","instanceId":state.instance_id(),
                    "historyKey":"scene-json-1a2b","file":file,"keep":keep})
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let staged = serde_json::to_value(
        write_request(&state, &root, &write(&state, &info, &document, true), 40).unwrap(),
    )
    .unwrap();
    assert_eq!(staged["file"], "40.json.pending");
    assert_eq!(names(&dir), ["40.json.pending"]);
    assert_eq!(settle("40.json.pending", false)["settled"], true);
    assert!(names(&dir).is_empty());
    write_request(&state, &root, &write(&state, &info, &document, true), 41).unwrap();
    assert_eq!(settle("41.json.pending", true)["settled"], true);
    assert_eq!(names(&dir), ["41.json"]);
    assert_eq!(settle("41.json.pending", true)["settled"], false);
}

#[test]
fn keys_and_files_are_single_components() {
    assert!(valid_history_key("untitled-autosave"));
    assert!(valid_history_key("-my-scene-json-k3j2"));
    let long = "a".repeat(256);
    for bad in ["", "..", "a/b", "A", "a.b", long.as_str()] {
        assert!(!valid_history_key(bad), "{bad}");
    }
    let scratch = Scratch::new();
    let state = ApplicationMcp::default();
    for file in ["../1.json.pending", "1.json", "x.json.pending", ".1.tmp"] {
        let raw =
            json!({"apiVersion":2,"requestId":"history-settle","instanceId":state.instance_id(),
            "historyKey":"k","file":file,"keep":true})
            .to_string();
        assert!(
            settle_request(&state, &history(&scratch), &raw).is_err(),
            "{file}"
        );
    }
    let unknown = json!({"apiVersion":2,"requestId":"r","instanceId":state.instance_id(),
        "historyKey":"k","file":"1.json.pending","keep":true,"path":"/tmp"})
    .to_string();
    assert!(settle_request(&state, &history(&scratch), &unknown).is_err());
}
