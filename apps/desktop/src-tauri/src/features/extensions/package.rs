#[cfg(unix)]
use super::target_key;
use super::{MAX_ARCHIVE, MAX_FILES, MAX_PACKAGE, load_manifest};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

pub(super) fn portable_path(name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.contains('\\')
        || name.contains(':')
        || name.chars().any(|c| c.is_control())
    {
        return Err("Unsafe package path".into());
    }
    let path = Path::new(name);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("Unsafe package path".into());
    }
    for part in path.components() {
        let text = part.as_os_str().to_string_lossy();
        let stem = text.split('.').next().unwrap_or("").to_ascii_uppercase();
        if text.ends_with(['.', ' '])
            || [
                "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
                "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8",
                "LPT9",
            ]
            .contains(&stem.as_str())
        {
            return Err("Non-portable package path".into());
        }
    }
    Ok(path.to_path_buf())
}

pub(super) fn fingerprint(root: &Path) -> Result<String, String> {
    let mut paths = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let mut size = 0u64;
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_symlink() {
                return Err("Package symlink forbidden".into());
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                size += path.metadata().map_err(|e| e.to_string())?.len();
                paths.push(path);
                if paths.len() > MAX_FILES || size > MAX_PACKAGE {
                    return Err("Package exceeds limits".into());
                }
            }
        }
    }
    paths.sort();
    let mut hash = Sha256::new();
    for path in paths {
        let name = path
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        portable_path(&name)?;
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        hash.update((name.len() as u32).to_be_bytes());
        hash.update(name.as_bytes());
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    Ok(hex::encode(hash.finalize()))
}

pub(super) fn install_archive(archive: &Path, root: &Path) -> Result<String, String> {
    if archive.metadata().map_err(|e| e.to_string())?.len() > MAX_ARCHIVE {
        return Err("Archive exceeds 4 MiB".into());
    }
    let file = fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    if zip.len() > MAX_FILES {
        return Err("Archive exceeds 256 entries".into());
    }
    let staging = root.join(format!(".install-{}", rand::random::<u64>()));
    fs::create_dir(&staging).map_err(|e| e.to_string())?;
    let outcome = (|| -> Result<String, String> {
        let mut names = HashSet::new();
        let mut total = 0u64;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
            let name = entry
                .name()
                .map_err(|error| format!("Invalid archive filename: {error}"))?;
            let path = portable_path(name.trim_end_matches('/'))?;
            if !names.insert(name.to_ascii_lowercase()) {
                return Err("Duplicate package entry".into());
            }
            if entry.is_symlink() {
                return Err("Package symlink forbidden".into());
            }
            total += entry.size();
            if total > MAX_PACKAGE {
                return Err("Package exceeds 16 MiB".into());
            }
            let target = staging.join(path);
            if entry.is_dir() {
                fs::create_dir_all(target).map_err(|e| e.to_string())?;
            } else {
                fs::create_dir_all(target.parent().ok_or("Invalid package path")?)
                    .map_err(|e| e.to_string())?;
                let mut output = fs::File::create(&target).map_err(|e| e.to_string())?;
                std::io::copy(&mut (&mut entry).take(MAX_PACKAGE + 1), &mut output)
                    .map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = if entry.unix_mode().unwrap_or(0) & 0o111 != 0 {
                        0o700
                    } else {
                        0o600
                    };
                    fs::set_permissions(&target, fs::Permissions::from_mode(mode))
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        let manifest = load_manifest(&staging)?;
        #[cfg(unix)]
        if let Some(path) = manifest["binaries"][target_key()].as_str() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(staging.join(path), fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
        fingerprint(&staging)?;
        let id = manifest["id"]
            .as_str()
            .ok_or("Invalid package ID")?
            .to_owned();
        let dest = root.join("packages").join(&id);
        if dest.exists() {
            return Err("Already installed; remove old package before import".into());
        }
        fs::rename(&staging, dest).map_err(|e| e.to_string())?;
        Ok(id)
    })();
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    outcome
}
