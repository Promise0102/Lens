use crate::paths::{below, folder, move_new, no_link, nonce, remove_stage};
use crate::payload::extract;
use crate::release::{APP, OLD, Release, same_file, sha256};
use std::fs::{self, File};
use std::io::{self, Error, Read, Result};
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const GLASS: &str = r"glass\windhawk\";
const ENGINE: &str = r"glass\windhawk\appdata\engine\";

fn glass(path: &str) -> bool {
    path.to_ascii_lowercase().starts_with(GLASS)
}

fn repair_candidate(relative: &str) -> bool {
    let key = relative.to_ascii_lowercase();
    let Some(file) = key.strip_prefix(ENGINE) else {
        return false;
    };
    if file == "settings.ini" {
        return true;
    }
    let Some((dir, name)) = file.rsplit_once('\\') else {
        return false;
    };
    name.starts_with("local@")
        && ((dir == "mods" && name.ends_with(".ini") && name != "local@zen-explorer-styler.ini")
            || (dir == r"mods\64" && name.ends_with(".dll")))
}

// Create files under the target parent so its inherited permissions apply.
// MoveFileW refuses collisions and only this transaction's private part is removed.
pub fn publish_glass(mut input: impl Read, dest: &Path, size: u64) -> Result<()> {
    let part = below(dest.parent().unwrap(), &format!(".ld-{}.tmp", nonce()?))?;
    let mut file = File::create_new(&part)?;
    let result = (|| {
        let written = io::copy(&mut input, &mut file)?;
        file.sync_all()?;
        drop(file);
        if written != size {
            return Err(Error::other("系统玻璃文件写入不完整。"));
        }
        move_new(&part, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}

struct Upgrade<'a> {
    root: &'a Path,
    stage: &'a Path,
    archive: PathBuf,
    backups: Vec<String>,
    placed: Vec<(String, String)>,
}

impl Upgrade<'_> {
    fn backup(&mut self, name: &str) -> Result<()> {
        let dest = below(&self.archive, name)?;
        fs::create_dir_all(dest.parent().unwrap())?;
        move_new(&below(self.root, name)?, &dest)?;
        self.backups.push(name.to_owned());
        Ok(())
    }

    fn publish(&mut self, name: &str) -> Result<()> {
        let dest = below(self.root, name)?;
        fs::create_dir_all(dest.parent().unwrap())?;
        if dest.try_exists()? {
            if name.eq_ignore_ascii_case(APP) {
                return Err(Error::other(
                    "目标程序在安装过程中被其他程序写入，已停止升级。",
                ));
            }
            self.backup(name)?;
        }
        let from = below(self.stage, name)?;
        let expected = sha256(&from)?;
        if glass(name) {
            let input = File::open(from)?;
            let size = input.metadata()?.len();
            publish_glass(input, &dest, size)?;
        } else {
            move_new(&from, &dest)?;
        }
        self.placed.push((name.to_owned(), expected));
        Ok(())
    }

    fn unpublish(&self, name: &str, expected: &str) -> Result<()> {
        let dest = below(self.root, name)?;
        // A concurrent editor may own the file now. Never discard its changes
        // with the staging directory or replace them with our backup.
        if sha256(&dest)? != expected {
            return Err(Error::other("安装期间目标文件已被更改。"));
        }
        let mut from = below(self.stage, name)?;
        if glass(name) {
            from = below(self.stage, &format!(".rollback-{}", nonce()?))?;
        }
        move_new(&dest, &from)
    }

    fn rollback(&self, cause: Error) -> Error {
        let mut ok = true;
        for (name, digest) in self.placed.iter().rev() {
            ok &= self.unpublish(name, digest).is_ok();
        }
        for name in self.backups.iter().rev() {
            ok &= (|| move_new(&below(&self.archive, name)?, &below(self.root, name)?))().is_ok();
        }
        if !ok {
            return Error::other(format!(
                "未能完全回退，请保留备份目录并检查被占用的文件。\n{}\n{cause}",
                self.archive.display()
            ));
        }
        // Only prune empty directories. Never remove a file written by someone else.
        for rel in &self.backups {
            if let Ok(path) = below(&self.archive, rel) {
                for parent in path
                    .ancestors()
                    .skip(1)
                    .take_while(|p| p.starts_with(&self.archive))
                {
                    let _ = fs::remove_dir(parent);
                }
            }
        }
        if !self.backups.is_empty() {
            let _ = fs::remove_dir(self.archive.parent().unwrap());
        }
        Error::other(format!(
            "文件写入失败，已回退所做的更改。请检查剩余空间或文件占用后重试。\n{cause}"
        ))
    }

    fn prune_retired(&self) {
        for dir in [
            r"Plugins",
            r"Glass\Windhawk\ModsRuntime\32",
            r"Glass\Windhawk\ModsRuntime\64",
            r"Glass\Windhawk\ModsRuntime",
            r"Glass\Windhawk\AppData\Engine\Mods\32",
        ] {
            let prefix = format!("{dir}\\");
            if self.backups.iter().any(|item| item.starts_with(&prefix))
                && let Ok(path) = below(self.root, dir)
            {
                let _ = fs::remove_dir(path);
            }
        }
    }
}

impl Release {
    pub fn install(
        &self,
        bytes: &[u8],
        chosen: &str,
        check_closed: impl Fn(&Path) -> Result<()>,
        mut notify: impl FnMut(u32) -> Result<()>,
        repair: bool,
    ) -> Result<Option<PathBuf>> {
        let root = folder(chosen)?;
        let launcher = self.target(&root)?;
        check_closed(&root)?;
        let id = nonce()?;
        let parent = root.parent().unwrap();
        fs::create_dir_all(parent)?;
        let stage = below(parent, &format!(".Lens-{id}"))?;
        fs::create_dir(&stage)?;
        let mut last = None;
        let mut progress = |value| {
            if last != Some(value) {
                notify(value)?;
                last = Some(value);
            }
            Ok(())
        };
        let result = (|| {
            let paths = extract(bytes, &stage, &mut progress)?;
            if folder(chosen)? != root || self.target(&root)? != launcher {
                return Err(Error::other("安装目录已更改，请重试。"));
            }
            check_closed(&root)?;
            if !root.try_exists()? {
                move_new(&stage, &root)?;
                progress(97)?;
                return Ok(None);
            }
            let mut now = Default::default();
            unsafe {
                GetLocalTime(&mut now);
            }
            let folder_name = format!(
                r"安装备份\{:04}{:02}{:02}-{:02}{:02}{:02}-{id}",
                now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
            );
            let archive = below(&root, &folder_name)?;
            let mut changed = Vec::new();
            for (index, name) in paths.iter().enumerate() {
                let dest = below(&root, name)?;
                if dest.is_dir() {
                    return Err(Error::other(format!(
                        "目标文件和已有目录同名，安装已停止。\n{name}"
                    )));
                }
                if !dest.try_exists()?
                    || (repair && repair_candidate(name))
                    || !same_file(&dest, &below(&stage, name)?)?
                {
                    if dest.is_file() {
                        below(&archive, name)?;
                    }
                    changed.push(name.as_str());
                }
                progress(62 + ((index + 1) * 17 / paths.len()) as u32)?;
            }
            let retired = if launcher.is_some() {
                self.pending(&root)?
            } else {
                Vec::new()
            };
            if changed.is_empty() && retired.is_empty() {
                return Ok(None);
            }
            for name in &retired {
                below(&archive, name)?;
            }
            check_closed(&root)?;
            if folder(chosen)? != root || self.target(&root)? != launcher {
                return Err(Error::other("安装目标已更改。"));
            }
            let mut transaction = Upgrade {
                root: &root,
                stage: &stage,
                archive,
                backups: Vec::new(),
                placed: Vec::new(),
            };
            if launcher.is_some() {
                let archive_root = transaction.archive.parent().unwrap();
                no_link(archive_root)?;
                fs::create_dir_all(archive_root)?;
                fs::create_dir(&transaction.archive)?;
            }
            let commit = (|| {
                if let Some(app) = launcher {
                    transaction.backup(app)?;
                    if app == OLD && !self.legacy(&below(&transaction.archive, OLD)?) {
                        return Err(Error::other("旧主程序在升级期间发生变化，已停止升级。"));
                    }
                    if !changed.contains(&APP) {
                        changed.push(APP);
                    }
                }
                for name in retired {
                    if launcher == Some(name) {
                        continue;
                    }
                    let dest = below(&root, name)?;
                    if !dest.is_file() || sha256(&dest)? != self.retired[name] {
                        continue;
                    }
                    transaction.backup(name)?;
                    if sha256(&below(&transaction.archive, name)?)? != self.retired[name] {
                        return Err(Error::other("旧版组件在安装时发生变化，已停止升级。"));
                    }
                }
                for (index, name) in changed.iter().enumerate() {
                    transaction.publish(name)?;
                    progress(79 + ((index + 1) * 18 / changed.len()) as u32)?;
                }
                Ok(())
            })();
            if let Err(cause) = commit {
                return Err(transaction.rollback(cause));
            }
            transaction.prune_retired();
            Ok((!transaction.backups.is_empty()).then_some(transaction.archive))
        })();
        let _ = remove_stage(&stage);
        result
    }
}
