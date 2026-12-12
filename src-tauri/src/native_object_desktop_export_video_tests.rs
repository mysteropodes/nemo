//! The stamped temp work directory a native video export renders its frames into (#2375).
use crate::native_object_desktop_export::video_intermediate;
use std::fs;

#[test]
fn video_intermediate_admits_only_a_new_directory_in_a_stamped_temp_work_directory() {
    let temp = std::env::temp_dir();
    let stamp = format!(
        "{}{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            % 1_000_000_000
    );
    let work = temp.join(format!("sm-export-{stamp}"));
    let other = temp.join(format!("sm-other-{stamp}"));
    let link = temp.join(format!("sm-export-{stamp}9"));
    fs::create_dir(&work).unwrap();
    fs::create_dir(&other).unwrap();
    fs::create_dir(work.join(format!("sm-export-{stamp}"))).unwrap();

    // Raw (as JavaScript sends it) and canonical (as admission re-checks it) spellings both pass.
    assert!(video_intermediate(&work.join("nemo-native-opacity-1-2")));
    assert!(video_intermediate(
        &work.canonicalize().unwrap().join("nemo-native-opacity-1-2")
    ));

    // The work directory itself, temp's own children, and anything nested deeper are not the shape.
    assert!(!video_intermediate(&work));
    assert!(!video_intermediate(&temp.join("frames")));
    assert!(!video_intermediate(&other.join("frames")));
    assert!(!video_intermediate(
        &work.join(format!("sm-export-{stamp}")).join("frames")
    ));
    // Missing work directory, unstamped/overlong/non-digit names, relative and dotted paths.
    assert!(!video_intermediate(
        &temp.join("sm-export-1").join("frames")
    ));
    assert!(!video_intermediate(&temp.join("sm-export-").join("frames")));
    assert!(!video_intermediate(
        &temp.join(format!("sm-export-{stamp}x")).join("frames")
    ));
    assert!(!video_intermediate(std::path::Path::new(
        "sm-export-1/frames"
    )));
    assert!(!video_intermediate(
        &work
            .join("..")
            .join(format!("sm-export-{stamp}"))
            .join("frames")
    ));
    assert!(!video_intermediate(&work.join("frames").join("..")));
    assert!(!video_intermediate(&work.join(".")));

    // A symlinked work directory is refused even though it is stamped and lives in temp.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&other, &link).unwrap();
        assert!(!video_intermediate(&link.join("frames")));
        fs::remove_file(&link).unwrap();
    }
    let _ = link;
    fs::remove_dir_all(&work).unwrap();
    fs::remove_dir_all(&other).unwrap();
}
