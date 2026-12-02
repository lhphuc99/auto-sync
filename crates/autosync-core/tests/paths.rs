use std::fs;
use std::path::PathBuf;

use autosync_core::transfer::paths::{check_space, part_path, sanitize_rel_path, unique_path, validate_offer, PathError};
use autosync_core::FileEntry;

fn entry(p: &str) -> FileEntry {
    FileEntry { file_id: 0, rel_path: p.into(), size: 1, blake3: String::new() }
}

#[test]
fn keeps_normal_relative_paths_and_unicode() {
    assert_eq!(sanitize_rel_path("a.txt").unwrap(), PathBuf::from("a.txt"));
    assert_eq!(
        sanitize_rel_path("Ảnh Đà Lạt/2024/IMG_01.HEIC").unwrap(),
        PathBuf::from("Ảnh Đà Lạt").join("2024").join("IMG_01.HEIC")
    );
    assert_eq!(sanitize_rel_path(r"folder\sub\x.bin").unwrap(), PathBuf::from("folder").join("sub").join("x.bin"));
}

#[test]
fn rejects_traversal_and_absolute_paths() {
    for bad in ["../etc/passwd", "a/../../b", "/etc/passwd", r"\windows\x", "C:/x", r"C:\x", "", "a//b", "./a"] {
        assert!(sanitize_rel_path(bad).is_err(), "{bad:?} must be rejected");
    }
}

#[test]
fn rejects_windows_forbidden_names_and_chars() {
    for bad in ["a<b", "a>b", "a:b", "a\"b", "a|b", "a?b", "a*b", "CON", "nul.txt", "dir/COM1", "LPT9.log", "name.", "name ", "tab\tname"] {
        assert!(sanitize_rel_path(bad).is_err(), "{bad:?} must be rejected");
    }
    assert!(sanitize_rel_path("console.txt").is_ok());
}

#[test]
fn whole_offer_rejected_when_one_path_is_bad() {
    assert!(validate_offer(&[entry("ok.txt"), entry("dir/ok2.txt")]).is_ok());
    let err = validate_offer(&[entry("ok.txt"), entry("../evil")]).unwrap_err();
    assert!(matches!(err, PathError::Invalid(_)));
}

#[test]
fn unique_path_appends_counter_before_extension() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("report.pdf");
    assert_eq!(unique_path(&p), p);
    fs::write(&p, b"x").unwrap();
    assert_eq!(unique_path(&p), dir.path().join("report (1).pdf"));
    fs::write(dir.path().join("report (1).pdf"), b"x").unwrap();
    assert_eq!(unique_path(&p), dir.path().join("report (2).pdf"));
    let noext = dir.path().join("README");
    fs::write(&noext, b"x").unwrap();
    assert_eq!(unique_path(&noext), dir.path().join("README (1)"));
    let tar = dir.path().join("a.tar.gz");
    fs::write(&tar, b"x").unwrap();
    assert_eq!(unique_path(&tar), dir.path().join("a.tar (1).gz"));
}

#[test]
fn part_file_sits_next_to_target() {
    let p = PathBuf::from("/x/y/movie.mp4");
    assert_eq!(part_path(&p), PathBuf::from("/x/y/movie.mp4.part"));
}

#[test]
fn disk_space_check() {
    let dir = tempfile::tempdir().unwrap();
    assert!(check_space(dir.path(), 1024).is_ok());
    let err = check_space(dir.path(), u64::MAX).unwrap_err();
    assert!(matches!(err, PathError::DiskFull { .. }), "{err:?}");
}
