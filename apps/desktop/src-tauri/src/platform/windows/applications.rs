//! AppsFolder exposes both packaged and classic Start menu launch targets.
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use windows::{
    Win32::{
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::Com::CoTaskMemFree,
        UI::Shell::{
            BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
            KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY,
            SIGDN_PARENTRELATIVEPARSING,
        },
    },
    core::{Interface, PWSTR},
};

struct InstalledApp {
    name: String,
    id: String,
}

type Catalog = Arc<[InstalledApp]>;
static CACHE: Mutex<Option<(Instant, Catalog)>> = Mutex::const_new(None);

// Shell display names and property strings are allocated by the COM task allocator.
fn shell_string(value: windows::core::Result<PWSTR>) -> Option<String> {
    let ptr = value.ok()?;
    if ptr.is_null() {
        return None;
    }
    let text = unsafe { ptr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(ptr.0.cast())) };
    text.filter(|s| !s.trim().is_empty())
}

fn application(item: IShellItem) -> Option<InstalledApp> {
    let name = shell_string(unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) })?;
    let id = item
        .cast::<IShellItem2>()
        .ok()
        .and_then(|props| shell_string(unsafe { props.GetString(&PKEY_AppUserModel_ID) }))
        .or_else(|| shell_string(unsafe { item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) }))?;
    Some(InstalledApp { name, id })
}

fn discover() -> Result<Catalog, String> {
    let _apartment = super::apartment::ComApartment::enter()?;
    let folder: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) }
            .map_err(|error| error.to_string())?;
    let items: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }
        .map_err(|error| error.to_string())?;
    let mut apps = Vec::new();
    loop {
        let mut batch = [const { None }; 32];
        let mut count = 0;
        unsafe { items.Next(&mut batch, Some(&mut count)) }.map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        apps.extend(batch.into_iter().flatten().filter_map(application));
    }
    Ok(apps.into())
}

async fn installed() -> Catalog {
    let mut cache = CACHE.lock().await;
    if let Some((updated, apps)) = &*cache {
        if updated.elapsed() < Duration::from_secs(60) {
            return apps.clone();
        }
    }
    let scan = tokio::task::spawn_blocking(discover);
    let apps = match tokio::time::timeout(Duration::from_secs(8), scan).await {
        Ok(Ok(Ok(apps))) => apps,
        _ => {
            crate::app::logging::append(
                "Windows AppsFolder discovery unavailable; keeping previous launch targets",
            );
            cache
                .as_ref()
                .map(|(_, apps)| apps.clone())
                .unwrap_or_default()
        }
    };
    *cache = Some((Instant::now(), apps.clone()));
    apps
}

pub async fn names() -> Vec<String> {
    installed()
        .await
        .iter()
        .map(|app| app.name.clone())
        .collect()
}

fn resolve(apps: &[InstalledApp], target: &str) -> String {
    apps.iter()
        .find(|app| app.name.eq_ignore_ascii_case(target))
        .map(|app| format!("shell:AppsFolder\\{}", app.id))
        .unwrap_or_else(|| target.to_owned())
}

pub async fn launch_target(target: &str) -> String {
    // Explicit paths, executables and protocols do not need discovery.
    if target.contains(['\\', '/', ':']) || target.ends_with(".exe") || target.ends_with(".lnk") {
        return target.to_owned();
    }
    resolve(&installed().await, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an interactive Windows Shell"]
    fn enumerates_launchable_apps() {
        let start = Instant::now();
        let apps = discover().unwrap();
        eprintln!("AppsFolder: {} apps in {:?}", apps.len(), start.elapsed());
        assert!(!apps.is_empty());
        assert!(
            apps.iter()
                .all(|app| !app.name.is_empty() && !app.id.is_empty())
        );
    }

    #[test]
    fn resolves_installed_names_without_restricting_custom_targets() {
        let apps = vec![InstalledApp {
            name: "Une application".into(),
            id: "Vendor.Package!App".into(),
        }];
        assert_eq!(
            resolve(&apps, "UNE APPLICATION"),
            "shell:AppsFolder\\Vendor.Package!App"
        );
        assert_eq!(
            resolve(&apps, "C:\\Mes apps\\outil.exe"),
            "C:\\Mes apps\\outil.exe"
        );
        assert_eq!(resolve(&apps, "outil.exe"), "outil.exe");
    }
}
