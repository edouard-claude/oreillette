use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

pub fn endpoint(url: &str) -> Option<String> {
    let addr = url
        .strip_prefix("http://")?
        .strip_suffix("/v1/chat/completions")?
        .parse::<std::net::SocketAddr>()
        .ok()?;
    (addr.ip().is_loopback() && addr.port() != 0 && !url.contains('%'))
        .then(|| format!("http://{addr}/v1/chat/completions"))
}

pub fn request(
    config: &Value,
    context: Value,
    cancel: &AtomicBool,
) -> Result<String, &'static str> {
    let url = endpoint(
        config["URL"]
            .as_str()
            .unwrap_or("http://127.0.0.1:8080/v1/chat/completions"),
    )
    .ok_or("URL locale invalide")?;
    let model = config["MODEL"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("modèle non configuré")?;
    let ms = config["TIMEOUT_MS"]
        .as_str()
        .unwrap_or("1500")
        .parse::<u64>()
        .ok()
        .filter(|v| (100..=10000).contains(v))
        .ok_or("délai invalide")?;
    let body=json!({"model":model,"temperature":0.1,"stream":false,"max_tokens":128,
 "messages":[{"role":"system","content":include_str!("system.txt")},{"role":"user","content":context.to_string()}]}).to_string();
    if body.len() > 65536 {
        return Err("contexte trop long");
    }
    // No transcript in argv, environment, temporary files or curl diagnostics.
    let mut child = Command::new("/usr/bin/curl")
        .env_clear()
        .args([
            "-q",
            "--silent",
            "--fail",
            "--noproxy",
            "*",
            "--proto",
            "=http",
            "--max-filesize",
            "65536",
            "--max-time",
            &format!("{:.3}", ms as f64 / 1000.),
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            "--write-out",
            "%{http_code}",
            &url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "curl indisponible")?;
    let Some(mut input) = child.stdin.take() else {
        return Err("entrée indisponible");
    };
    let Some(output) = child.stdout.take() else {
        return Err("sortie indisponible");
    };
    let reader = thread::spawn(move || {
        input.write_all(body.as_bytes())?;
        drop(input);
        let mut bytes = vec![];
        output.take(65540).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let status = loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            break child.wait();
        }
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(e);
            }
        }
    };
    let bytes = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or("modèle indisponible")?;
    match status.ok().and_then(|s| s.code()) {
        Some(0) => {}
        Some(28) => return Err("délai dépassé"),
        _ => return Err("modèle indisponible"),
    }
    let payload = bytes.strip_suffix(b"200").ok_or("réponse HTTP refusée")?;
    let response: Value = serde_json::from_slice(payload).map_err(|_| "réponse invalide")?;
    response["choices"][0]["message"]["content"]
        .as_str()
        .map(String::from)
        .ok_or("réponse invalide")
}
