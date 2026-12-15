use crate::service::root;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::CString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
const SOURCE: &str = "https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v3-coreml/resolve/7dd20fe6b1797d35f5e3307e8b1732d9a178edfe";
const NAME: &str = "parakeet-tdt-0.6b-v3";
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn manifest() -> Result<Vec<(String, u64, String)>> {
    serde_json::from_str(include_str!("../native/model.json")).map_err(err)
}
fn verify(path: &Path, size: u64, hash: &str) -> Result<()> {
    let mut f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if f.metadata().map_err(err)?.len() != size {
        return Err(format!("wrong size: {}", path.display()));
    }
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h).map_err(err)?;
    if format!("{:x}", h.finalize()) != hash {
        return Err(format!("SHA-256 mismatch: {}", path.display()));
    }
    Ok(())
}
fn check(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        return Err(format!("expected Core ML directory: {}", dir.display()));
    }
    for (name, size, hash) in manifest()? {
        verify(&dir.join(name), size, &hash)?
    }
    Ok(())
}
fn candidates() -> Result<Vec<PathBuf>> {
    if let Some(p) = env::var_os("OREILLETTE_MODEL_PATH") {
        return Ok(vec![PathBuf::from(p)]);
    }
    let home = env::home_dir().ok_or("HOME missing")?;
    let support = home.join("Library/Application Support");
    let mut paths = vec![];
    for parent in [
        root(false)?.join("models"),
        support.join("FluidAudio/Models"),
        home.join(
            ".cache/huggingface/hub/models--FluidInference--parakeet-tdt-0.6b-v3-coreml/snapshots",
        ),
        support.join("Spokenly/Models"),
    ] {
        if parent.join("Encoder.mlmodelc").exists() {
            paths.push(parent.clone())
        }
        if let Ok(entries) = fs::read_dir(parent) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.join("Encoder.mlmodelc").exists()
                    || entry
                        .file_name()
                        .to_string_lossy()
                        .to_lowercase()
                        .contains("parakeet")
                {
                    paths.push(p)
                }
            }
        }
    }
    Ok(paths)
}
pub fn find() -> Result<CString> {
    let mut failures = vec![];
    for p in candidates()? {
        match check(&p) {
            Ok(()) => {
                return CString::new(
                    p.canonicalize()
                        .map_err(err)?
                        .as_os_str()
                        .as_encoded_bytes(),
                )
                .map_err(err);
            }
            Err(e) => failures.push(e),
        }
    }
    if failures.is_empty() {
        Err(format!(
            "model_missing: Parakeet TDT v3, 483105645 bytes, {SOURCE}. Set OREILLETTE_MODEL_PATH or call download_model after explicit consent."
        ))
    } else {
        Err(failures.join(", "))
    }
}
pub fn list() -> Result<Value> {
    let mut entries = vec![];
    for path in candidates()? {
        let error = check(&path).err();
        let size = manifest()?
            .into_iter()
            .filter_map(|(name, _, _)| path.join(name).metadata().ok().map(|m| m.len()))
            .sum::<u64>();
        entries.push(json!({"name":path.file_name().map(|s|s.to_string_lossy()),"path":path,"bytes":size,"format":if path.join("Encoder.mlmodelc").exists(){"Core ML"}else{"unknown"},"compatible":error.is_none(),"reason":error}));
    }
    Ok(json!(entries))
}
pub fn status() -> Result<Value> {
    let dir = root(false)?;
    let mut out = json!({"model_id":"parakeet-v3","name":"Parakeet TDT v3","bytes":483105645,"source":SOURCE,"format":"Core ML","compatible":false});
    match find() {
        Ok(p) => {
            out["compatible"] = json!(true);
            out["path"] = json!(p.to_string_lossy())
        }
        Err(e) => {
            out["reason"] = json!(e);
            out["progress"] = json!(fs::read_to_string(dir.join("progress")).ok());
        }
    }
    Ok(out)
}
pub fn gate() -> Result<fs::File> {
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root(false)?.join("capture-or-download.lock"))
        .map_err(err)?;
    f.try_lock()
        .map_err(|_| "capture or download in progress")?;
    Ok(f)
}
fn eligible() -> Result<()> {
    if env::var_os("OREILLETTE_MODEL_PATH").is_some() {
        return Err("OREILLETTE_MODEL_PATH set, refusing download".into());
    }
    if find().is_ok() {
        return Err("compatible model already present".into());
    }
    Ok(())
}
pub fn launch(args: &Value) -> Result<Value> {
    if args["user_confirmed"] != true || args["model_id"] != "parakeet-v3" {
        return Err("explicit consent and model_id parakeet-v3 required".into());
    }
    let guard = gate()?;
    eligible()?;
    drop(guard);
    Command::new(env::current_exe().map_err(err)?)
        .arg("setup")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(err)?;
    Ok(json!({"started":true}))
}
pub fn setup() -> Result<()> {
    let _guard = gate()?;
    eligible()?;
    let dir = root(false)?;
    let progress = dir.join("progress");
    let models = dir.join("models");
    let staging = dir.join(".partial");
    let result = (|| -> Result<()> {
        if models.join(NAME).exists() {
            return Err("destination already exists".into());
        }
        fs::create_dir_all(&models).map_err(err)?;
        let files = manifest()?;
        for (i, (name, size, hash)) in files.iter().enumerate() {
            fs::write(&progress, format!("{i}/{}", files.len())).map_err(err)?;
            let path = staging.join(name);
            if verify(&path, *size, hash).is_ok() {
                continue;
            }
            fs::create_dir_all(path.parent().ok_or("bad manifest")?).map_err(err)?;
            if path.metadata().is_ok_and(|m| m.len() >= *size) {
                fs::remove_file(&path).map_err(err)?
            }
            let status = Command::new("/usr/bin/curl")
                .args([
                    "-q",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "-fsSL",
                    "--retry",
                    "3",
                    "-C",
                    "-",
                    "-o",
                ])
                .arg(&path)
                .arg(format!("{SOURCE}/{name}"))
                .status()
                .map_err(err)?;
            if !status.success() {
                return Err(format!("failed to fetch {name}"));
            }
            verify(&path, *size, hash)?;
        }
        fs::rename(staging, models.join(NAME)).map_err(err)
    })();
    fs::write(
        progress,
        result.as_ref().map_or_else(|e| e.as_str(), |_| "done"),
    )
    .map_err(err)?;
    result
}
