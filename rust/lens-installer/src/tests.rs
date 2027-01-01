use crate::{
    install::publish_glass,
    paths::{folder, relative, wide},
    payload::extract,
    release::{APP, OLD, Release, VERSION, app_version, sha256},
    shortcut::{self, Apartment},
};
use std::{
    env, fs,
    io::{Cursor, Error, Result, Write},
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{Foundation::FreeLibrary, System::LibraryLoader::*};
use zip::{ZipWriter, write::SimpleFileOptions};

fn sandbox() -> PathBuf {
    let path =
        folder(&env::var("LENS_SETUP_FIXTURES").expect("use installer/self-test.ps1")).unwrap();
    assert_eq!(path.parent(), Some(env::temp_dir().as_path()));
    assert!(
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("Lens-SelfTest-")
    );
    assert_eq!(
        fs::read_to_string(path.join("test-run.marker")).unwrap(),
        "isolated"
    );
    path
}

fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn put(path: impl AsRef<Path>, contents: &str) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn install(release: &Release, bytes: &[u8], root: &Path) -> Result<Option<PathBuf>> {
    release.install(
        bytes,
        &root.to_string_lossy(),
        |path| {
            assert_eq!(path, root);
            Ok(())
        },
        |_| Ok(()),
        false,
    )
}

fn interrupt(release: &Release, bytes: &[u8], root: &Path) {
    let result = release.install(
        bytes,
        &root.to_string_lossy(),
        |_| Ok(()),
        |progress| {
            if progress > 79 {
                return Err(Error::other("interrupted"));
            }
            Ok(())
        },
        false,
    );
    assert!(result.unwrap_err().to_string().contains("已回退"));
}

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn substitute(bytes: &mut [u8], token: &[u8], value: &[u8]) {
    assert_eq!(token.len(), value.len());
    let mut count = 0;
    for i in 0..=bytes.len() - token.len() {
        if &bytes[i..i + token.len()] == token {
            bytes[i..i + token.len()].copy_from_slice(value);
            count += 1;
        }
    }
    assert_eq!(count, 2); // local header + central directory
}

#[test]
fn raw_paths_reject_traversal_devices_and_streams() {
    for path in [
        r"Lens/../escape",
        r"Lens/a\.\b",
        "Lens/CON.txt",
        "Lens/NUL",
        "Lens/COM¹.exe",
        "Lens/abc. ",
        r"Lens/\share",
        "Lens/dir//file",
        "Lens/ads:stream",
        "Lens/./name",
        "Lens/file.",
        "../Lens/file",
        r"Lens/C:\tmp\file",
        r"Lens/CONOUT$",
    ] {
        assert!(relative(path).is_err(), "{path}");
    }
    for path in [
        "Lens/Data/file",
        "Lens/WALLPAPERS/a",
        "Lens/Lyrics/x",
        "Lens/安装备份/a",
    ] {
        assert!(relative(path).unwrap().is_none());
    }
    for path in [
        r"X:\",
        r"\\server\share",
        r"X:\dir\..",
        r"X:\AUX.txt",
        r"X:\dir\ads:x",
    ] {
        assert!(folder(path).is_err());
    }
    assert_eq!(
        relative("./Lens/ui/图标.txt").unwrap().as_deref(),
        Some(r"ui\图标.txt")
    );
}

#[test]
fn bad_entries_are_refused_before_extracting() {
    // This relative sentinel cannot be reached because each package is invalid.
    let unused = Path::new("");
    for name in [
        "Lens/../unsafe",
        "Lens/Plugins/plugin.dll",
        "Lens/old.plugin",
        "Lens/Glass/Windhawk/ModsRuntime/64/shim.dll",
        "Lens/Glass/retired.wh.cpp",
    ] {
        let data = archive(&[(name, b"unused")]);
        let error = extract(&data, unused, &mut |_| Ok(())).unwrap_err();
        assert!(!error.to_string().contains("缺少主程序"), "{name}");
    }
    let mut bytes = archive(&[("Lens/file1", b"a"), ("Lens/file2", b"b")]);
    substitute(&mut bytes, b"file2", b"file1");
    assert!(
        extract(&bytes, unused, &mut |_| Ok(()))
            .unwrap_err()
            .to_string()
            .contains("重复")
    );
    let bytes = archive(&[("Lens/FILE", b"a"), ("Lens/file", b"b")]);
    assert!(
        extract(&bytes, unused, &mut |_| Ok(()))
            .unwrap_err()
            .to_string()
            .contains("重复")
    );
}

#[test]
#[ignore = "run installer/self-test.ps1 with isolated fixtures"]
fn package_resources_and_mixed_names() {
    let base = sandbox();
    for format in ["tar", "utf8"] {
        let exe = base.join(format!("{format}.exe"));
        let expected = fs::read(base.join(format!("{format}.zip"))).unwrap();
        // Map resources only: never execute the installer, show its window, or load code.
        unsafe {
            let module = LoadLibraryExW(
                wide(exe).as_ptr(),
                null_mut(),
                LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
            );
            assert!(!module.is_null());
            for (id, kind) in [(1, 24), (101, 14), (102, 10), (103, 5), (1, 16)] {
                let resource = FindResourceW(module, id as _, kind as _);
                assert!(!resource.is_null(), "missing resource {id}/{kind}");
                let len = SizeofResource(module, resource);
                assert!(len > 0);
                if kind == 10 {
                    let data = LockResource(LoadResource(module, resource));
                    assert!(!data.is_null());
                    let bytes = std::slice::from_raw_parts(data.cast::<u8>(), len as usize);
                    assert!(expected == bytes, "wrong embedded ZIP");
                }
            }
            crate::setup::check_hidden_dialog(module, &base);
            FreeLibrary(module);
        }
    }
    let app = fs::read(base.join(r"payload\Lens\Lens.exe")).unwrap();
    let mut bytes = archive(&[
        ("Lens/Lens.exe", &app),
        ("Lens/Lens.ico", b"ico"),
        ("Lens/GBXX.txt", b"gbk"),
        ("Lens/原生.txt", b"utf8"),
    ]);
    substitute(&mut bytes, b"GBXX", &[0xcd, 0xbc, 0xb1, 0xea]);
    let dest = base.join("mixed");
    install(&Release::default(), &bytes, &dest).unwrap();
    assert_eq!(text(dest.join("图标.txt")), "gbk");
    assert_eq!(text(dest.join("原生.txt")), "utf8");
    if let Some(path) = env::var_os("LENS_TEST_LAUNCHER") {
        assert_eq!(app_version(Path::new(&path)), Some(VERSION));
    }
}

fn legacy_migration(base: &Path, bytes: &[u8], root: &Path) {
    let desk = root.join("temporary-desktop");
    let dest = root.join("棱光桌面");
    fs::create_dir_all(&desk).unwrap();
    fs::create_dir_all(&dest).unwrap();
    let old = dest.join(OLD);
    let old_icon = dest.join("LumaDesk.ico");
    let bin = dest.join(APP);
    let state = dest.join(r"Data\preferences.json");
    let previous = desk.join("棱光桌面.lnk");
    let current = desk.join("Lens.lnk");
    fs::copy(base.join(OLD), &old).unwrap();
    put(&old_icon, "old icon");
    put(&state, "untouched");
    let mut release = Release::default();
    assert!(!release.legacy(&old));
    release.retired.insert(OLD, sha256(&old).unwrap());
    release
        .retired
        .insert("LumaDesk.ico", sha256(&old_icon).unwrap());
    assert!(release.legacy(&old));
    shortcut::save(&previous, &old).unwrap();
    assert_eq!(release.find_at(&desk), Some(dest.clone()));
    put(&bin, "unrelated");
    assert!(install(&release, bytes, &dest).is_err());
    assert_eq!(text(&bin), "unrelated");
    assert!(release.legacy(&old));
    fs::remove_file(&bin).unwrap();
    interrupt(&release, bytes, &dest);
    assert!(release.legacy(&old) && !bin.exists());
    assert_eq!(text(&old_icon), "old icon");
    assert_eq!(text(&state), "untouched");
    let backup = install(&release, bytes, &dest).unwrap().unwrap();
    assert!(release.legacy(&backup.join(OLD)));
    assert!(!old.exists() && !old_icon.exists());
    assert_eq!(text(backup.join("LumaDesk.ico")), "old icon");
    assert_eq!(text(&state), "untouched");
    assert_eq!(app_version(&bin), Some(VERSION));
    shortcut::save(&current, &base.join(OLD)).unwrap();
    let hash = sha256(&current).unwrap();
    assert!(release.write_at(&desk, &dest, Some(&backup)).is_err());
    assert_eq!(sha256(&current).unwrap(), hash);
    assert!(previous.exists());
    fs::remove_file(&current).unwrap();
    release.write_at(&desk, &dest, Some(&backup)).unwrap();
    assert!(backup.join("棱光桌面.lnk").exists() && !previous.exists());
    assert_eq!(release.find_at(&desk), Some(dest.clone()));
    assert_eq!(shortcut::plain_target(&current, true).unwrap(), bin);
    shortcut::save(&previous, &base.join(OLD)).unwrap();
    let hash = sha256(&previous).unwrap();
    release.write_at(&desk, &dest, Some(&backup)).unwrap();
    assert_eq!(sha256(&previous).unwrap(), hash);
}

fn glass_repair(release: &Release, bytes: &[u8], root: &Path) {
    let engine = root.join(r"Glass\Windhawk\AppData\Engine");
    let sample = engine.join("settings.ini");
    put(&sample, "previous");
    interrupt(release, bytes, root);
    assert_eq!(text(&sample), "previous");
    let saved = install(release, bytes, root).unwrap().unwrap();
    assert_eq!(text(&sample), "fixture");
    assert_eq!(
        text(saved.join(sample.strip_prefix(root).unwrap())),
        "previous"
    );
    let collision = engine.join("user.txt");
    put(&collision, "untouched");
    assert!(publish_glass(&b"x"[..], &collision, 1).is_err());
    let partial = engine.join("partial.tmp");
    assert!(publish_glass(&b"x"[..], &partial, 2).is_err());
    assert!(!partial.exists());
    assert!(fs::read_dir(&engine).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".ld-")
    }));
    let repair = release
        .install(bytes, &root.to_string_lossy(), |_| Ok(()), |_| Ok(()), true)
        .unwrap()
        .unwrap();
    let glass = Path::new(r"Glass\Windhawk");
    for name in [
        r"AppData\Engine\settings.ini",
        r"AppData\Engine\Mods\local@zen-startmenu-acrylic.ini",
        r"AppData\Engine\Mods\local@zen-notificationcenter-acrylic.ini",
        r"AppData\Engine\Mods\local@windows-11-settings-styler-fork.ini",
        r"AppData\Engine\Mods\64\local@zen-explorer-styler_1.dll",
        r"AppData\Engine\Mods\64\local@zen-startmenu-acrylic_2.dll",
        r"AppData\Engine\Mods\64\local@zen-notificationcenter-acrylic_3.dll",
        r"AppData\Engine\Mods\64\local@windows-11-settings-styler-fork_4.dll",
    ] {
        assert_eq!(text(repair.join(glass).join(name)), "fixture");
        assert_eq!(text(root.join(glass).join(name)), "fixture");
    }
    for name in [
        r"AppData\settings.ini",
        r"AppData\Engine\Mods\local@zen-explorer-styler.ini",
        r"AppData\Engine\Mods\64\other-runtime.dll",
        "windhawk.ini",
    ] {
        assert!(!repair.join(glass).join(name).exists());
        assert_eq!(text(root.join(glass).join(name)), "fixture");
    }
    assert_eq!(text(&collision), "untouched");
    assert!(install(release, bytes, root).unwrap().is_none());
}

fn retirement(mut release: Release, bytes: &[u8], root: &Path) {
    assert_eq!(release.retired.len(), 52);
    for (name, digest) in &mut release.retired {
        let file = root.join(name);
        put(&file, "old release fixture");
        *digest = sha256(&file).unwrap();
    }
    let custom = r"Plugins\LumaDeskLyrics-1.0.0.plugin";
    let extra = root.join(r"Plugins\user.plugin");
    put(&extra, "mine");
    put(root.join(custom), "custom");
    assert_eq!(release.pending(root).unwrap().len(), 51);
    interrupt(&release, bytes, root);
    for name in release.retired.keys() {
        if *name != custom {
            assert_eq!(text(root.join(name)), "old release fixture");
        }
    }
    let saved = install(&release, bytes, root).unwrap().unwrap();
    for name in release.retired.keys() {
        if *name == custom {
            continue;
        }
        assert!(!root.join(name).exists());
        assert_eq!(text(saved.join(name)), "old release fixture");
    }
    assert_eq!(text(root.join(custom)), "custom");
    assert!(install(&release, bytes, root).unwrap().is_none());
    put(root.join(custom), "old release fixture");
    let saved = install(&release, bytes, root).unwrap().unwrap();
    assert_eq!(text(saved.join(custom)), "old release fixture");
    assert!(!root.join(custom).exists());
    assert_eq!(text(extra), "mine");
    assert!(install(&release, bytes, root).unwrap().is_none());
}

#[test]
#[ignore = "run installer/self-test.ps1 with isolated fixtures"]
fn offline_install_migrate_repair_retire_and_rollback() {
    let base = sandbox();
    let _com = Apartment::enter().unwrap();
    for format in ["tar", "utf8"] {
        let bytes = fs::read(base.join(format!("{format}.zip"))).unwrap();
        let work = base.join(format);
        fs::create_dir(&work).unwrap();
        legacy_migration(&base, &bytes, &work);
        let root = work.join("Lens");
        let release = Release::default();
        let run = || install(&release, &bytes, &root);
        assert!(run().unwrap().is_none());
        let app = root.join(APP);
        let file = root.join(r"ui\图标.txt");
        let state = root.join(r"Data\mine.txt");
        assert_eq!(app_version(&app), Some(VERSION));
        assert_eq!(text(&file), "package");
        assert!(!root.join("Data").exists() && !root.join("Plugins").exists());
        put(&state, "mine");
        put(root.join("private.txt"), "alpha");
        put(&file, "custom");
        let backup = run().unwrap().unwrap();
        assert_eq!(text(backup.join(r"ui\图标.txt")), "custom");
        assert_eq!(text(&file), "package");
        assert_eq!(text(&state), "mine");
        assert!(run().unwrap().is_none());
        glass_repair(&release, &bytes, &root);
        assert!(
            release
                .install(
                    &bytes,
                    &root.to_string_lossy(),
                    |_| Err(Error::other("running")),
                    |_| Ok(()),
                    false
                )
                .is_err()
        );
        put(&file, "prior");
        interrupt(&release, &bytes, &root);
        assert_eq!(text(&file), "prior");
        retirement(release, &bytes, &root);
        assert_eq!(text(&state), "mine");
        assert_eq!(text(root.join("private.txt")), "alpha");
        fs::copy(base.join(r"newer\Lens.exe"), &app).unwrap();
        assert!(
            install(&Release::default(), &bytes, &root)
                .unwrap_err()
                .to_string()
                .contains("更新版本")
        );
        put(&app, "other application");
        assert!(install(&Release::default(), &bytes, &root).is_err());
        assert_eq!(text(app), "other application");
        let bad = archive(&[("Lens/../unsafe.txt", b"bad")]);
        assert!(install(&Release::default(), &bad, &work.join("rejected")).is_err());
        assert!(!work.join("unsafe.txt").exists());
    }
}

#[test]
#[ignore = "run installer/self-test.ps1 with isolated fixtures"]
fn rollback_conflict_preserves_modified_file_and_backup() {
    let base = sandbox();
    let root = base.join("conflict");
    let release = Release::default();
    let bytes = fs::read(base.join("utf8.zip")).unwrap();
    install(&release, &bytes, &root).unwrap();
    let path = root.join(r"ui\图标.txt");
    let data = root.join(r"Data\mine.txt");
    put(&path, "prior");
    put(&data, "mine");
    let error = release
        .install(
            &bytes,
            &root.to_string_lossy(),
            |_| Ok(()),
            |progress| {
                if progress > 79 {
                    put(&path, "concurrent edit");
                    return Err(Error::other("interrupted"));
                }
                Ok(())
            },
            false,
        )
        .unwrap_err();
    assert!(error.to_string().contains("未能完全回退"));
    assert_eq!(text(&path), "concurrent edit");
    assert_eq!(text(&data), "mine");
    let archive = fs::read_dir(root.join("安装备份"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(text(archive.join(r"ui\图标.txt")), "prior");
    assert_eq!(app_version(&root.join(APP)), Some(VERSION));
}
