//! Native extension API 1. Packages are inert until the user approves their
//! fingerprint; target-specific executables speak bounded JSON-lines stdio.
mod package;
mod registry;
mod runtime;
mod validation;
use package::{fingerprint, install_archive, portable_path};
use registry::{read_object, write_private_json};
pub use runtime::ActionRequest;
use runtime::Runtime;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Notify, watch},
};
use validation::{load_manifest, parse_reference, validate_snapshot, validate_values};

const MAX_MESSAGE: usize = 64 * 1024;
const MAX_ARCHIVE: u64 = 4 * 1024 * 1024;
const MAX_PACKAGE: u64 = 16 * 1024 * 1024;
const MAX_FILES: usize = 256;
const MAX_PACKAGES: usize = 64;

struct Worker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    sequence: u64,
}

impl Worker {
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.sequence += 1;
        let request = json!({"id":self.sequence,"method":method,"params":params});
        let mut data = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
        if data.len() > MAX_MESSAGE {
            return Err("Extension request exceeds 64 KiB".into());
        }
        data.push(b'\n');
        let io = async {
            self.stdin
                .write_all(&data)
                .await
                .map_err(|e| e.to_string())?;
            self.stdin.flush().await.map_err(|e| e.to_string())?;
            let mut response = Vec::new();
            loop {
                let byte = self.stdout.read_u8().await.map_err(|e| e.to_string())?;
                if byte == b'\n' {
                    break;
                }
                response.push(byte);
                if response.len() > MAX_MESSAGE {
                    return Err("Extension response exceeds 64 KiB".into());
                }
            }
            let result: Value =
                serde_json::from_slice(&response).map_err(|_| "Invalid extension JSON response")?;
            if result["id"].as_u64() != Some(self.sequence) {
                return Err("Extension response ID mismatch".into());
            }
            if result.get("error").is_some_and(|error| !error.is_null()) {
                return Err("Extension handler failed; contact its author".into());
            }
            Ok(result["result"].clone())
        };
        tokio::time::timeout(Duration::from_secs(5), io)
            .await
            .map_err(|_| "Extension timed out (5 s limit)".to_owned())?
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

struct Package {
    manifest: Value,
    path: PathBuf,
    digest: String,
    enabled: bool,
    approved: String,
    status: String,
    error: String,
    settings: Value,
    worker: Option<Runtime>,
    snapshot: Value,
    updated_at: f64,
}

impl Package {
    fn status(&self) -> String {
        self.worker
            .as_ref()
            .map(Runtime::status)
            .unwrap_or_else(|| self.status.clone())
    }
    fn view(&self) -> runtime::View {
        self.worker
            .as_ref()
            .map(Runtime::view)
            .unwrap_or_else(|| runtime::View {
                status: self.status.clone(),
                error: self.error.clone(),
                snapshot: self.snapshot.clone(),
                updated_at: self.updated_at,
            })
    }
}

pub struct ExtensionHost {
    root: PathBuf,
    active: watch::Receiver<bool>,
    pub changed: Arc<Notify>,
    packages: HashMap<String, Package>,
    errors: Vec<String>,
    registry: Value,
    registry_error: Option<String>,
    published_catalog: HashMap<String, (String, bool)>,
}

impl ExtensionHost {
    pub fn new(root: PathBuf, active: watch::Receiver<bool>) -> Result<Self, String> {
        fs::create_dir_all(root.join("packages")).map_err(|e| e.to_string())?;
        let mut host = Self {
            root,
            active,
            changed: Default::default(),
            packages: HashMap::new(),
            errors: Vec::new(),
            registry: json!({}),
            registry_error: None,
            published_catalog: HashMap::new(),
        };
        host.rescan()?;
        Ok(host)
    }

    pub fn describe(&self) -> Value {
        let mut packages: Vec<_> = self.packages.values().collect();
        packages.sort_by_key(|package| package.manifest["id"].as_str().unwrap_or("").to_owned());
        let extensions: Vec<Value> = packages.into_iter().map(|package| {
            let view = package.view();
            let secret_names: HashSet<_> = package.manifest["settings"].as_array().into_iter().flatten()
                .filter(|field| field["type"] == "password").filter_map(|field| field["name"].as_str()).collect();
            let public_settings: serde_json::Map<String, Value> = package.settings.as_object().into_iter().flat_map(|settings| settings.iter())
                .filter(|(name, _)| !secret_names.contains(name.as_str())).map(|(name, value)| (name.clone(), value.clone())).collect();
            let secret_fields_set: Vec<&str> = secret_names.into_iter().filter(|name| package.settings[*name].as_str().is_some_and(|value| !value.is_empty())).collect();
            json!({"manifest":package.manifest,"digest":package.digest,"enabled":package.enabled,"status":view.status,
                "error":view.error,"updated_at":view.updated_at,"settings":public_settings,"secret_fields_set":secret_fields_set})
        }).collect();
        json!({"api_version":1,"directory":self.root,"extensions":extensions,"errors":self.errors})
    }

    /// Only manifests and readiness affect the catalog. Polling a dashboard
    /// should not rebuild all action and source descriptors.
    pub fn changed_catalog(&mut self) -> Option<Value> {
        let next: HashMap<_, _> = self
            .packages
            .iter()
            .map(|(id, package)| {
                (
                    id.clone(),
                    (package.digest.clone(), package.status() == "ready"),
                )
            })
            .collect();
        if self.published_catalog == next {
            return None;
        }
        self.published_catalog = next;
        Some(self.catalog())
    }

    pub fn catalog(&self) -> Value {
        let mut actions = Vec::new();
        let mut sources = Vec::new();
        let mut dashboards = Vec::new();
        for package in self.packages.values() {
            let manifest = &package.manifest;
            let id = manifest["id"].as_str().unwrap_or("");
            let supported = self
                .published_catalog
                .get(id)
                .is_some_and(|(_, ready)| *ready);
            for (group, output) in [
                ("actions", &mut actions),
                ("sources", &mut sources),
                ("dashboards", &mut dashboards),
            ] {
                if let Some(specs) = manifest[group].as_array() {
                    for spec in specs {
                        let Some(name) = spec["id"].as_str() else {
                            continue;
                        };
                        let mut entry = spec.clone();
                        let key = format!("ext:{id}/{name}");
                        entry["extension"] = json!(id);
                        entry["extension_name"] = manifest["name"].clone();
                        entry["supported"] = json!(supported);
                        entry["capability"] = Value::Null;
                        if group == "actions" {
                            entry["kind"] = json!(key);
                            entry["category"] = json!("extensions");
                        } else {
                            entry["name"] = json!(key);
                        }
                        output.push(entry);
                    }
                }
            }
        }
        json!({"actions":actions,"sources":sources,"dashboards":dashboards})
    }

    pub fn snapshots(&self) -> Value {
        let mut out = serde_json::Map::new();
        for (id, package) in &self.packages {
            let view = package.view();
            if view.status == "ready" {
                out.insert(id.clone(), view.snapshot);
            }
        }
        Value::Object(out)
    }

    pub fn rescan(&mut self) -> Result<(), String> {
        self.registry_error = None;
        self.registry = match read_object(&self.root.join("registry.json")) {
            Ok(value) => value,
            Err(error) => {
                self.registry_error = Some(error);
                json!({})
            }
        };
        self.errors = self.registry_error.clone().into_iter().collect();
        let mut paths: Vec<_> = fs::read_dir(self.root.join("packages"))
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && !path.is_symlink())
            .collect();
        paths.sort();
        if paths.len() > MAX_PACKAGES {
            self.errors
                .push("Maximum 64 installed extensions; extra packages ignored".into());
        }
        let mut found = HashMap::new();
        for path in paths.into_iter().take(MAX_PACKAGES) {
            let name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("")
                .to_owned();
            let loaded = (|| -> Result<Package, String> {
                let manifest = load_manifest(&path)?;
                if manifest["id"] != name {
                    return Err("Package directory name does not match manifest ID".into());
                }
                let digest = fingerprint(&path)?;
                let saved = &self.registry[&name];
                let approved = saved["approved"].as_str().unwrap_or("").to_owned();
                let enabled = saved["enabled"].as_bool() == Some(true);
                let settings =
                    read_object(&self.root.join("data").join(&name).join("settings.json"))?;
                let status = if !manifest["binaries"][target_key()].is_string() {
                    "unsupported"
                } else if self.registry_error.is_some() || (enabled && approved != digest) {
                    "untrusted"
                } else if enabled {
                    "starting"
                } else {
                    "disabled"
                };
                Ok(Package {
                    manifest,
                    path: path.clone(),
                    digest,
                    enabled,
                    approved,
                    status: status.into(),
                    error: String::new(),
                    settings,
                    worker: None,
                    snapshot: json!({}),
                    updated_at: 0.0,
                })
            })();
            match loaded {
                Ok(package) => {
                    found.insert(name, package);
                }
                Err(error) => self.errors.push(format!("{name}: {error}")),
            }
        }
        self.packages = found;
        Ok(())
    }

    pub async fn manage(&mut self, request: Value) -> Result<Value, String> {
        let operation = request["operation"]
            .as_str()
            .ok_or("Extension operation missing")?;
        let id = request["id"].as_str().unwrap_or("");
        match operation {
            "rescan" => self.rescan()?,
            "install" => {
                let path = request["path"].as_str().ok_or("Archive path missing")?;
                install_archive(Path::new(path), &self.root)?;
                self.rescan()?;
            }
            "enable" => {
                if self.registry_error.is_some() {
                    return Err("Repair registry.json before approving extensions".into());
                }
                let package = self.packages.get_mut(id).ok_or("Extension not installed")?;
                if request["trust"] != true
                    || request["digest"].as_str() != Some(package.digest.as_str())
                    || fingerprint(&package.path)? != package.digest
                {
                    return Err("Approve the current package fingerprint first".into());
                }
                if !package.manifest["binaries"][target_key()].is_string() {
                    return Err(
                        "No native binary for this operating system and architecture".into(),
                    );
                }
                package.enabled = true;
                package.approved = package.digest.clone();
                package.status = "starting".into();
                package.error.clear();
                self.save_registry(id)?;
                self.start(id)?;
            }
            "disable" | "restart" => {
                let package = self.packages.get_mut(id).ok_or("Extension not installed")?;
                if operation == "restart"
                    && (!package.enabled || package.approved != package.digest)
                {
                    return Err("Approve and enable the extension first".into());
                }
                if let Some(runtime) = package.worker.take() {
                    runtime.stop().await;
                }
                package.snapshot = json!({});
                package.updated_at = 0.0;
                package.status = if operation == "restart" {
                    "starting"
                } else {
                    "disabled"
                }
                .into();
                if operation == "disable" {
                    package.enabled = false;
                    self.save_registry(id)?;
                } else {
                    self.start(id)?;
                }
            }
            "configure" => {
                let package = self.packages.get_mut(id).ok_or("Extension not installed")?;
                let values = request["settings"]
                    .as_object()
                    .ok_or("Settings must be an object")?;
                let mut merged = package.settings.as_object().cloned().unwrap_or_default();
                for (name, value) in values {
                    if !(package.manifest["settings"]
                        .as_array()
                        .is_some_and(|fields| fields.iter().any(|field| field["name"] == *name)))
                    {
                        return Err(format!("Unknown setting: {name}"));
                    }
                    if value != "" {
                        merged.insert(name.clone(), value.clone());
                    }
                }
                let merged = Value::Object(merged);
                validate_values(&package.manifest["settings"], &merged)?;
                let path = self.root.join("data").join(id).join("settings.json");
                write_private_json(&path, &merged)?;
                package.settings = merged;
                if let Some(runtime) = package.worker.take() {
                    runtime.stop().await;
                }
                package.snapshot = json!({});
                if package.enabled {
                    package.status = "starting".into();
                    self.start(id)?;
                }
            }
            "remove" => {
                if request["confirm"] != true {
                    return Err("Confirm removal first".into());
                }
                let mut package = self.packages.remove(id).ok_or("Extension not installed")?;
                if let Some(runtime) = package.worker.take() {
                    runtime.stop().await;
                }
                fs::create_dir_all(self.root.join("trash")).map_err(|e| e.to_string())?;
                let target =
                    self.root
                        .join("trash")
                        .join(format!("{}-{}", id, rand::random::<u64>()));
                fs::rename(&package.path, target).map_err(|e| e.to_string())?;
                if let Some(registry) = self.registry.as_object_mut() {
                    registry.remove(id);
                }
                write_private_json(&self.root.join("registry.json"), &self.registry)?;
            }
            _ => return Err("Unknown extension operation".into()),
        }
        Ok(json!({"ok":true}))
    }

    fn save_registry(&mut self, id: &str) -> Result<(), String> {
        let package = self.packages.get(id).ok_or("Extension not installed")?;
        self.registry[id] = json!({"enabled":package.enabled,"approved":package.approved});
        write_private_json(&self.root.join("registry.json"), &self.registry)
    }

    fn start(&mut self, id: &str) -> Result<(), String> {
        let package = self.packages.get_mut(id).ok_or("Extension not installed")?;
        if package.worker.is_some() {
            return Ok(());
        }
        if !package.enabled || package.approved != fingerprint(&package.path)? {
            package.status = "untrusted".into();
            return Err("Package changed; approve it again".into());
        }
        let executable = package.manifest["binaries"][target_key()]
            .as_str()
            .ok_or("No native binary for this target")?;
        let program = package.path.join(portable_path(executable)?);
        if !program.is_file() {
            return Err("Native extension binary missing".into());
        }
        let mut command = Command::new(program);
        #[cfg(target_os = "windows")]
        command.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
        command
            .current_dir(&package.path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|e| format!("Extension runtime could not start: {e}"))?;
        let stdin = child.stdin.take().ok_or("Extension stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("Extension stdout unavailable")?;
        let worker = Worker {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            sequence: 0,
        };
        let data_dir = self.root.join("data").join(id).join("storage");
        fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
        let settings = validate_values(&package.manifest["settings"], &package.settings)?;
        package.worker = Some(Runtime::spawn(
            worker,
            package.manifest.clone(),
            self.active.clone(),
            self.changed.clone(),
            json!({"api_version":1,"extension_id":id,"settings":settings,"data_dir":data_dir,"platform":platform()}),
        ));
        Ok(())
    }

    /// Start due runtimes without waiting for any extension process.
    pub fn refresh(&mut self) {
        let ids: Vec<_> = self
            .packages
            .iter()
            .filter(|(_, package)| {
                package.enabled && package.worker.is_none() && package.status == "starting"
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Err(error) = self.start(&id) {
                if let Some(package) = self.packages.get_mut(&id) {
                    package.status = "error".into();
                    package.error = error;
                }
            }
        }
    }

    pub fn prepare_action(
        &self,
        reference: &str,
        arguments: &Value,
    ) -> Result<ActionRequest, String> {
        let (id, action) =
            parse_reference(reference).ok_or("Invalid extension action reference")?;
        let item = self.packages.get(id).ok_or("Extension missing")?;
        if !item.enabled || !matches!(item.status().as_str(), "starting" | "ready") {
            return Err("Extension unavailable; check Extensions".into());
        }
        let spec = item.manifest["actions"]
            .as_array()
            .and_then(|actions| actions.iter().find(|entry| entry["id"] == action))
            .ok_or("Extension action not declared")?;
        let checked = validate_values(&spec["arguments"], arguments)?;
        Ok(item
            .worker
            .as_ref()
            .ok_or("Extension worker unavailable")?
            .action(json!({"action":action,"arguments":checked})))
    }

    #[cfg(test)]
    pub async fn poll_all(&mut self) {
        self.refresh();
        for package in self.packages.values() {
            if let Some(runtime) = &package.worker {
                let _ = runtime.poll().await;
            }
        }
    }

    #[cfg(test)]
    pub async fn execute(&self, reference: &str, arguments: &Value) -> Result<String, String> {
        self.prepare_action(reference, arguments)?.run().await
    }
}

fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else {
        "linux"
    }
}
fn target_key() -> &'static str {
    match (platform(), std::env::consts::ARCH) {
        ("darwin", "aarch64") => "darwin-aarch64",
        ("darwin", "x86_64") => "darwin-x86_64",
        ("win32", "aarch64") => "win32-aarch64",
        ("win32", "x86_64") => "win32-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("linux", "x86_64") => "linux-x86_64",
        _ => "unsupported",
    }
}
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_manifest_and_references() {
        assert!(parse_reference("ext:com.example.timer/start").is_some());
        assert!(parse_reference("ext:../../etc/start").is_none());
        assert!(portable_path("bin/counter").is_ok());
        assert!(portable_path("../bin/counter").is_err());
        assert!(portable_path("CON.txt").is_err());
    }

    #[test]
    fn validates_typed_values() {
        let fields = json!([{"name":"count","type":"number","min":0,"max":5},{"name":"enabled","type":"boolean"}]);
        assert!(validate_values(&fields, &json!({"count":3,"enabled":true})).is_ok());
        assert!(validate_values(&fields, &json!({"count":7})).is_err());
    }

    #[test]
    fn accepts_only_packaged_native_binaries() {
        let root =
            std::env::temp_dir().join(format!("3decks-ext-manifest-{}", rand::random::<u64>()));
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join("bin/worker"), b"native").unwrap();
        let mut binaries = serde_json::Map::new();
        binaries.insert(target_key().into(), json!("bin/worker"));
        let mut manifest = json!({"api_version":1,"id":"com.example.native","version":"1.0.0",
            "name":{"en":"Native"},"description":{"en":"Test"},"author":"Example",
            "runtime":"native","binaries":binaries});
        let path = root.join("extension.json");
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(
            load_manifest(&root).unwrap()["platforms"],
            json!([platform()])
        );
        for runtime in ["python", "command"] {
            manifest["runtime"] = json!(runtime);
            fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
            assert!(load_manifest(&root).is_err());
        }
        manifest["runtime"] = json!("native");
        manifest["binaries"][target_key()] = json!("/usr/bin/true");
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(load_manifest(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn native_sdk_worker_requires_digest_approval_and_handles_actions() {
        let Some(executable) = std::env::var_os("DECKS_TEST_NATIVE_EXTENSION") else {
            return;
        };
        let root = std::env::temp_dir().join(format!("3decks-ext-test-{}", rand::random::<u64>()));
        let package = root.join("packages/com.example.worker");
        fs::create_dir_all(package.join("bin")).unwrap();
        let binary_name = if cfg!(windows) {
            "counter.exe"
        } else {
            "counter"
        };
        fs::copy(executable, package.join("bin").join(binary_name)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                package.join("bin").join(binary_name),
                fs::Permissions::from_mode(0o700),
            )
            .unwrap();
        }
        let mut binaries = serde_json::Map::new();
        binaries.insert(target_key().into(), json!(format!("bin/{binary_name}")));
        fs::write(package.join("extension.json"), serde_json::to_vec(&json!({
            "api_version":1,"id":"com.example.worker","version":"1.0.0",
            "name":{"en":"Worker","fr":"Worker"},"description":{"en":"Test worker","fr":"Test worker"},
            "author":"3Decks","runtime":"native","binaries":binaries,
            "actions":[{"id":"increment","title":{"en":"Increment","fr":"Incrémenter"},"arguments":[]}],
            "sources":[],"dashboards":[{"id":"overview","title":{"en":"Counter","fr":"Compteur"}}],"settings":[]
        })).unwrap()).unwrap();
        assert_eq!(
            load_manifest(&package).unwrap()["platforms"],
            json!([platform()])
        );
        let mut legacy = read_object(&package.join("extension.json")).unwrap();
        legacy["runtime"] = json!("python");
        fs::write(
            package.join("extension.json"),
            serde_json::to_vec(&legacy).unwrap(),
        )
        .unwrap();
        assert!(load_manifest(&package).is_err());
        legacy["runtime"] = json!("native");
        fs::write(
            package.join("extension.json"),
            serde_json::to_vec(&legacy).unwrap(),
        )
        .unwrap();
        let (_active, display) = tokio::sync::watch::channel(true);
        let mut host = ExtensionHost::new(root.clone(), display).unwrap();
        let digest = host.packages["com.example.worker"].digest.clone();
        assert!(host.manage(json!({"operation":"enable","id":"com.example.worker","trust":true,"digest":"wrong"})).await.is_err());
        host.manage(
            json!({"operation":"enable","id":"com.example.worker","trust":true,"digest":digest}),
        )
        .await
        .unwrap();
        host.poll_all().await;
        assert_eq!(
            host.describe()["extensions"][0]["status"],
            "ready",
            "{}",
            host.describe()
        );
        assert_eq!(
            host.execute("ext:com.example.worker/increment", &json!({}))
                .await
                .unwrap(),
            "Counter / Compteur: 1"
        );
        assert_eq!(
            host.snapshots()["com.example.worker"]["states"]["ready"],
            true
        );
        host.manage(json!({"operation":"disable","id":"com.example.worker"}))
            .await
            .unwrap();
        assert!(
            host.execute("ext:com.example.worker/increment", &json!({}))
                .await
                .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }
}
