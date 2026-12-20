use super::*;
use tempfile::tempdir;

fn write(base: &Path, rel: &str, bytes: &[u8]) {
    let file = base.join(rel);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}
fn relocate(data: &Path, to: &Path) -> Result<bool, String> {
    let from = resolve(data)?;
    let files = Inventory::scan(&from)?;
    move_files(data, &from, to, &files, |_, _| {}, |_| Ok(()))
}

#[test]
fn move_all_channels_and_cache_then_restore_without_touching_other_data() {
    let profile = tempdir().unwrap();
    let data = profile.path();
    fs::create_dir_all(Path::new(env!("CARGO_MANIFEST_DIR")).join("target")).unwrap();
    let dest = tempfile::Builder::new()
        .prefix("game path ")
        .tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("target"))
        .unwrap();
    let to = target_folder(&dest.path().join("其他磁盘"));
    fs::create_dir(to.parent().unwrap()).unwrap();
    let parts = [
        "clients/WindowsPlayer/LIVE/current.json",
        "clients/WindowsPlayer/LIVE/version-123/content/目录/字体.ttf",
        "clients/WindowsStudio64/zcanary/current.json",
        "packages/123.zip",
        "backups/WindowsStudio64/zcanary/overlays.json",
    ];
    let keep = [
        "rb-linker/settings.dat",
        "mods/custom/file",
        "EBWebView/profile",
        "fonts/custom.ttf",
        "updates/setup.exe",
        "original-fps.json",
    ];
    for path in parts.iter().chain(&keep) {
        write(data, path, path.as_bytes());
    }
    fs::create_dir_all(data.join("clients/empty")).unwrap();
    assert_eq!(resolve(data).unwrap(), data);
    let files = Inventory::scan(data).unwrap();
    assert_eq!(
        files.bytes,
        parts.iter().map(|s| s.len() as u64).sum::<u64>()
    );
    let mut pct = 0;
    assert!(move_files(
        data,
        data,
        &to,
        &files,
        |p, _| {
            assert!(p >= pct);
            pct = p
        },
        |_| Ok(())
    )
    .unwrap());
    assert_eq!(pct, 100);
    assert_eq!(resolve(data).unwrap(), to);
    assert!(to.join("clients/empty").is_dir());
    for path in parts {
        assert!(!data.join(path).exists());
        assert_eq!(fs::read(to.join(path)).unwrap(), path.as_bytes())
    }
    for path in keep {
        assert_eq!(fs::read(data.join(path)).unwrap(), path.as_bytes());
        assert!(!to.join(path).exists())
    }
    write(&to, "my-file.txt", b"keep");
    assert!(relocate(data, data).unwrap());
    assert_eq!(resolve(data).unwrap(), data);
    for path in parts {
        assert_eq!(fs::read(data.join(path)).unwrap(), path.as_bytes())
    }
    assert_eq!(fs::read(to.join("my-file.txt")).unwrap(), b"keep");
}

#[test]
fn new_install_uses_selected_disk_even_after_restart_and_fails_closed_if_missing() {
    let d = tempdir().unwrap();
    let root = d.path().join("local");
    fs::create_dir(&root).unwrap();
    let to = target_folder(d.path());
    assert_eq!(target_folder(&to), to);
    assert!(relocate(&root, &to).unwrap());
    assert_eq!(resolve(&root).unwrap(), to);
    let marker = to.join(MARKER);
    fs::write(&marker, "different disk").unwrap();
    assert!(resolve(&root).is_err());
    fs::remove_file(marker).unwrap();
    assert!(resolve(&root).is_err());
    assert!(!root.join("clients").exists());
    fs::write(root.join(POINTER), "{").unwrap();
    assert!(resolve(&root).is_err());
}

#[test]
fn interrupted_copy_or_late_client_start_keeps_original_and_cleans_stage() {
    let d = tempdir().unwrap();
    let root = d.path().join("local");
    let to = target_folder(d.path());
    write(&root, "clients/first", b"ok");
    write(&root, "packages/more", b"download");
    let files = Inventory::scan(&root).unwrap();
    let run = || {
        move_files(
            &root,
            &root,
            &to,
            &files,
            |_, _| {},
            |publish| {
                if publish {
                    Err("Player started".into())
                } else {
                    Ok(())
                }
            },
        )
    };
    assert_eq!(run().unwrap_err(), "Player started");
    fs::write(root.join("packages/more"), b"changed").unwrap();
    assert!(run().unwrap_err().contains("发生变化"));
    assert_eq!(fs::read(root.join("clients/first")).unwrap(), b"ok");
    assert_eq!(fs::read_dir(to).unwrap().count(), 0);
    assert_eq!(resolve(&root).unwrap(), root);
}

#[test]
fn refuses_overlaps_existing_data_and_invalid_destinations() {
    let d = tempdir().unwrap();
    let root = d.path().join("local");
    let to = target_folder(d.path());
    write(&root, "clients/a", b"game");
    write(&to, "other", b"unrelated");
    assert!(relocate(&root, &to).is_err());
    assert!(relocate(&root, &root).is_err());
    assert!(relocate(&root, &root.join("clients").join(FOLDER)).is_err());
    assert!(relocate(&root, Path::new("relative")).is_err());
    assert_eq!(fs::read(to.join("other")).unwrap(), b"unrelated");
    assert_eq!(fs::read(root.join("clients/a")).unwrap(), b"game");
    assert!(check_target(&root, &root, &d.path().join("clients"), 1).is_err());
    #[cfg(windows)]
    {
        assert!(check_target(
            &root,
            &root,
            &root.parent().unwrap().join(FOLDER).join(FOLDER),
            u64::MAX
        )
        .unwrap_err()
        .contains("空间不足"));
    }
}

#[test]
fn missing_staged_asset_prevents_switch_even_with_matching_byte_and_file_counts() {
    let d = tempdir().unwrap();
    let root = d.path().join("local");
    let to = target_folder(d.path());
    write(&root, "clients/game", b"original");
    write(&root, "packages/zip", b"package");
    let files = Inventory::scan(&root).unwrap();
    let error = move_files(
        &root,
        &root,
        &to,
        &files,
        |p, _| {
            if p == 88 {
                let stage = fs::read_dir(&to).unwrap().next().unwrap().unwrap().path();
                fs::rename(stage.join("clients/game"), stage.join("clients/other")).unwrap();
            }
        },
        |_| Ok(()),
    )
    .unwrap_err();
    assert!(error.contains("目标文件已变更"));
    assert_eq!(resolve(&root).unwrap(), root);
    assert_eq!(fs::read(root.join("clients/game")).unwrap(), b"original");
    assert_eq!(fs::read(root.join("packages/zip")).unwrap(), b"package");
    assert_eq!(fs::read_dir(to).unwrap().count(), 0);
}

#[test]
fn publication_conflict_does_not_replace_other_files_or_change_pointer() {
    let d = tempdir().unwrap();
    let root = d.path().join("local");
    let to = target_folder(d.path());
    write(&root, "clients/a", b"game");
    write(&root, "packages/b", b"cache");
    let files = Inventory::scan(&root).unwrap();
    let result = move_files(
        &root,
        &root,
        &to,
        &files,
        |_, _| {},
        |publish| {
            if !publish {
                return Ok(());
            }
            write(&to, "packages/c", b"external");
            Ok(())
        },
    );
    assert!(result.is_err());
    assert_eq!(resolve(&root).unwrap(), root);
    assert!(!to.join("clients").exists());
    assert_eq!(fs::read(to.join("packages/c")).unwrap(), b"external");
    assert_eq!(fs::read(root.join("clients/a")).unwrap(), b"game");
}

#[test]
fn cleanup_preserves_late_files_and_reports_incomplete() {
    let d = tempdir().unwrap();
    let root = d.path().join("local");
    let to = target_folder(d.path());
    write(&root, "clients/a", b"game");
    let files = Inventory::scan(&root).unwrap();
    let clean = move_files(
        &root,
        &root,
        &to,
        &files,
        |p, _| {
            if p == 90 {
                write(&root, "clients/late", b"keep")
            }
        },
        |_| Ok(()),
    )
    .unwrap();
    assert!(!clean);
    assert_eq!(resolve(&root).unwrap(), to);
    assert_eq!(fs::read(root.join("clients/late")).unwrap(), b"keep");
}
#[cfg(windows)]
#[test]
fn lock_excludes_other_launcher_until_release() {
    let d = tempdir().unwrap();
    let first = acquire(d.path()).unwrap();
    assert!(acquire(d.path()).is_err());
    drop(first);
    assert!(acquire(d.path()).is_ok());
}

#[test]
#[ignore = "creates 28,265 synthetic game files on the temp and checkout volumes"]
fn large_tree_migration() {
    let profile = tempdir().unwrap();
    let data = profile.path();
    fs::create_dir_all(Path::new(env!("CARGO_MANIFEST_DIR")).join("target")).unwrap();
    let dest = tempfile::Builder::new()
        .prefix("game-move-")
        .tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("target"))
        .unwrap();
    let to = target_folder(dest.path());
    let start = std::time::Instant::now();
    let bytes = vec![42; 2048];
    let large = vec![89; 8 * 1024 * 1024];
    for i in 0..28265 {
        write(
            data,
            &format!(
                "clients/WindowsPlayer/LIVE/test/content/fonts/group{}/{i}.bin",
                i / 100
            ),
            if i % 101 == 0 { &large } else { &bytes },
        );
    }
    let files = Inventory::scan(data).unwrap();
    eprintln!(
        "Generated {} bytes in {:?}. {} => {}",
        files.bytes,
        start.elapsed(),
        data.display(),
        to.display()
    );
    let now = std::time::Instant::now();
    let clean = move_files(
        data,
        data,
        &to,
        &files,
        |p, s| {
            if p % 10 == 0 {
                eprintln!("{p}% {s} {:?}", now.elapsed())
            }
        },
        |_| Ok(()),
    )
    .unwrap();
    assert!(clean);
    assert!(!data.join("clients").exists());
    assert_eq!(resolve(data).unwrap(), to);
    let moved = Inventory::scan(&to).unwrap();
    assert_eq!(moved.bytes, files.bytes);
    assert_eq!(moved.entries.len(), files.entries.len());
}

#[test]
fn cancel_during_copy_does_not_publish_or_retire_files() {
    let d = tempdir().unwrap();
    let root = d.path().join("local");
    let to = target_folder(d.path());
    write(&root, "clients/game", b"original");
    write(&root, "packages/more", b"package");
    let state = RuntimeState::default();
    *lock(&state.launch) = Phase::Moving;
    let files = Inventory::scan(&root).unwrap();
    let result = move_files(
        &root,
        &root,
        &to,
        &files,
        |_, _| *lock(&state.launch) = Phase::MoveCancelled,
        |publish| checkpoint(&state, publish),
    );
    assert!(result.unwrap_err().contains("取消迁移"));
    assert_eq!(resolve(&root).unwrap(), root);
    assert_eq!(fs::read(root.join("clients/game")).unwrap(), b"original");
    assert_eq!(fs::read_dir(to).unwrap().count(), 0);
    *lock(&state.launch) = Phase::Moving;
    checkpoint(&state, true).unwrap();
    assert_eq!(*lock(&state.launch), Phase::FinishingMove);
}
