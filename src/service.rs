use crate::coach::{
    self, Coach,
    guard::{Action, Guard},
};
use crate::macos::{Menu, StatusIndicator};
use crate::{
    domain::*,
    live::{CoreAudio, Stream, Transcriber, TranscriptStore},
    macos,
};
use serde_json::{Value as V, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
// Independent synthetic sessions for side-by-side desktop tests.
fn demo_slot() -> String {
    std::env::var("OREILLETTE_DEMO_SLOT")
        .ok()
        .filter(|v| !v.is_empty() && v.len() <= 10 && v.bytes().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_default()
}
pub fn root(demo: bool) -> Result<PathBuf> {
    let path = std::env::home_dir()
        .ok_or("HOME missing")?
        .join("Library/Application Support")
        .join(if demo {
            let slot = demo_slot();
            if slot.is_empty() {
                "oreillette-demo".to_owned()
            } else {
                format!("oreillette-demo-{slot}")
            }
        } else {
            "oreillette".to_owned()
        });
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path.join("sessions"))
        .map_err(err)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).map_err(err)?;
    Ok(path)
}
fn transcript(root: &Path, id: &str) -> Result<PathBuf> {
    if id.is_empty() || !id.chars().all(|c| c.is_alphanumeric() || c == '-') {
        return Err("invalid session_id".into());
    }
    Ok(root.join("sessions").join(format!("{id}.jsonl")))
}
fn read_file(path: &Path) -> Result<Vec<Segment>> {
    let bytes = fs::read(path).map_err(err)?;
    bytes
        .split_inclusive(|c| *c == b'\n')
        .filter(|row| row.ends_with(b"\n"))
        .map(|row| serde_json::from_slice(row).map_err(err))
        .collect()
}
fn page(rows: &[Segment], cursor: usize, limit: usize) -> Result<V> {
    let rest = rows.get(cursor..).ok_or("invalid cursor")?;
    let n = rest.len().min(limit);
    Ok(json!({"cursor":cursor+n,"segments":&rest[..n],"has_more":rest.len()>n}))
}
fn socket(dir: &Path) -> PathBuf {
    dir.join("oreillette.sock")
}
fn exchange(mut s: UnixStream, req: &V) -> Result<V> {
    s.set_read_timeout(Some(Duration::from_secs(120)))
        .map_err(err)?;
    writeln!(s, "{req}").map_err(err)?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(err)?;
    serde_json::from_str::<Result<V>>(&line).map_err(err)?
}
pub fn call(req: &V, demo: bool) -> Result<V> {
    let dir = root(demo)?;
    let name = req["name"].as_str().ok_or("tool missing")?;
    let args = &req["arguments"];
    let id = args["session_id"].as_str().unwrap_or_default();
    if name == "model_status" {
        if demo {
            return Ok(json!({"demo":true}));
        }
        return crate::models::status();
    }
    if name == "download_model" && !demo {
        return crate::models::launch(args);
    }
    if name == "read" {
        let rows = read_file(&transcript(&dir, id)?)?;
        return page(
            &rows,
            args["from_cursor"].as_u64().ok_or("from_cursor required")? as usize,
            args["limit"].as_u64().unwrap_or(100).clamp(1, 500) as usize,
        );
    }
    let mut request = json!({"name":name,"arguments":args});
    if name == "start" {
        if args["consent_confirmed"] != true {
            return Err("consent_required".into());
        }
        if let Ok(s) = UnixStream::connect(socket(&dir)) {
            return exchange(s, &request);
        }
        request["settings"] = coach::config(args)?;
        if demo && std::env::var("OREILLETTE_DEMO_HOUR").as_deref() == Ok("1") {
            request["hour"] = json!(true);
        }
        request["language"] = json!(crate::language::configured()?);
        if !demo {
            request["path"] = json!(macos::model()?.to_string_lossy());
        }
    }
    if let Ok(s) = UnixStream::connect(socket(&dir)) {
        return exchange(s, &request);
    }
    match name {
        "status" => return Ok(json!({"state":"stopped"})),
        "wait_next" | "stop" => {
            let path = transcript(&dir, id)?;
            let rows = read_file(&path)?;
            let mut out = if name == "wait_next" {
                page(
                    &rows,
                    args["cursor"].as_u64().ok_or("cursor required")? as usize,
                    500,
                )?
            } else {
                json!({"count":rows.len(),"path":path})
            };
            out["state"] = json!("stopped");
            out["elapsed_s"] = json!(rows.last().map_or(0., |s| s.t_end));
            return Ok(out);
        }
        "start" => {}
        _ => return Err("unknown tool".into()),
    }
    let exe = std::env::current_exe().map_err(err)?;
    let bundle = exe
        .ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|x| x == "app"))
        .ok_or("run from Oreillette.app")?;
    let mut open = Command::new("/usr/bin/open");
    if demo && !demo_slot().is_empty() {
        open.arg("--env")
            .arg(format!("OREILLETTE_DEMO_SLOT={}", demo_slot()));
    }
    let status = open
        .arg("-n")
        .arg(bundle)
        .arg("--args")
        .arg(if demo { "serve-demo" } else { "serve" })
        .status()
        .map_err(err)?;
    if !status.success() {
        return Err("open failed".into());
    }
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(100));
        if let Ok(s) = UnixStream::connect(socket(&dir)) {
            return exchange(s, &request);
        }
    }
    Err("app startup timed out".into())
}
#[derive(Default)]
struct Session {
    id: String,
    language: &'static str,
    start: Option<Instant>,
    rows: Vec<Segment>,
    last: Option<Instant>,
    cursor: usize,
    levels: [f32; 2],
    warning: Option<String>,
    stop: bool,
    done: bool,
    error: Option<String>,
    ready: bool,
    paused: bool,
    coach: V,
    client: Option<coach::Client>,
}
type Shared = Arc<Mutex<Session>>;
fn respond(state: &Shared, req: &V, dir: &Path) -> Result<V> {
    let args = &req["arguments"];
    let began = Instant::now();
    let timeout = Duration::from_secs(args["timeout_s"].as_u64().unwrap_or(20).min(25));
    loop {
        {
            let mut s = state.lock().map_err(err)?;
            if let Some(e) = &s.error {
                return Err(e.clone());
            }
            let elapsed = s.start.map_or(0., |t| t.elapsed().as_secs_f64());
            let mut out = json!({"session_id":s.id,"language":s.language,"state":if s.done{"stopped"}else if s.paused{"paused"}else if s.ready{"recording"}else{"starting"},"elapsed_s":elapsed,"cursor":s.cursor,"levels":{"me":s.levels[0],"them":s.levels[1]},"warning":s.warning,"last_error":s.error});
            out["coach"] = s.coach.clone();
            match req["name"].as_str() {
                Some("status") => return Ok(out),
                Some("start") if args["consent_confirmed"] != true => {
                    return Err("consent_required".into());
                }
                Some("start") if s.done => return Err("session ended".into()),
                Some("start") if s.ready => return Ok(out),
                Some("start") => {}
                _ if args["session_id"] != s.id => return Err("unknown session".into()),
                Some("stop") => {
                    s.stop = true;
                    if s.done {
                        out["count"] = json!(s.rows.len());
                        out["path"] = json!(transcript(dir, &s.id)?);
                        return Ok(out);
                    }
                }
                Some("show_hint") => {
                    if !s.ready
                        || s.paused
                        || s.stop
                        || s.done
                        || Menu.stopped()
                        || macos::blocked()
                    {
                        return Err("display unavailable".into());
                    }
                    let cursor = s.rows.len();
                    let from = args["cursor"].as_u64().ok_or("cursor required")? as usize;
                    if s.client.is_none() {
                        return Err("client mode required".into());
                    }
                    if from > 0 && from == s.cursor && from < cursor {
                        // Let the client reconsider its hint using exactly the missing speech.
                        let mut update = page(&s.rows, from, 200)?;
                        s.cursor = from + (cursor - from).min(200);
                        update["accepted"] = json!(false);
                        update["reason"] = json!("new_speech");
                        return Ok(update);
                    }
                    if s.cursor != cursor || from != cursor {
                        return Err("stale cursor".into());
                    }
                    s.client
                        .as_mut()
                        .ok_or("client mode required")?
                        .submit(args, cursor)?;
                    return Ok(json!({"accepted":true}));
                }
                Some("wait_next") => {
                    let c = args["cursor"].as_u64().ok_or("cursor required")? as usize;
                    if c > s.rows.len() {
                        return Err("invalid cursor".into());
                    }
                    if let Some(client) = &mut s.client {
                        client.poll = Some(Instant::now());
                    }
                    let rest = s.rows.get(c..).ok_or("invalid cursor")?;
                    let expired = began.elapsed()
                        >= if s.client.is_some() {
                            timeout.min(Duration::from_secs(5))
                        } else {
                            timeout
                        };
                    let allowed = s.last.is_none_or(|t| t.elapsed() >= Duration::from_secs(8));
                    if s.done
                        || s.client.is_some() && (expired || !rest.is_empty())
                        || allowed && (expired || rest.iter().any(|r| r.speaker == Speaker::Them))
                    {
                        let p = page(&s.rows, c, 200)?;
                        out["cursor"] = p["cursor"].clone();
                        out["segments"] = p["segments"].clone();
                        out["has_more"] = p["has_more"].clone();
                        if !rest.is_empty() {
                            s.last = Some(Instant::now());
                            s.cursor = c + s.rows.len().saturating_sub(c).min(200);
                        }
                        return Ok(out);
                    }
                    if expired {
                        out["segments"] = json!([]);
                        out["cursor"] = json!(c);
                        return Ok(out);
                    }
                }
                _ => return Err("unknown tool".into()),
            }
        }
        thread::sleep(Duration::from_millis(80));
    }
}
fn record(state: &Shared, dir: &Path, req: &V, demo: bool) -> Result<()> {
    let _gate = if demo {
        None
    } else {
        Some(crate::models::gate()?)
    };
    let title = req["arguments"]["title"]
        .as_str()
        .ok_or("title required")?
        .chars()
        .take(50)
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>();
    let date = Command::new("/bin/date")
        .arg("+%Y%m%d-%H%M%S")
        .output()
        .map_err(err)?;
    let id = format!(
        "{}-{}-{title}",
        String::from_utf8_lossy(&date.stdout).trim(),
        std::process::id()
    );
    let file = transcript(dir, &id)?;
    let language = crate::language::parse(req["language"].as_str().unwrap_or("auto"))?;
    state.lock().map_err(err)?.language = language;
    let model = macos::Parakeet {
        path: std::ffi::CString::new(req["path"].as_str().unwrap_or_default()).map_err(err)?,
        language: std::ffi::CString::new(language).map_err(err)?,
    };
    if !demo {
        model.decode(&[0.; 16000])?;
    }
    let mut stream = Stream::new(&model, &file)?;
    if let Some(words) = req["arguments"]["glossary"].as_array() {
        stream.glossary = words
            .iter()
            .filter_map(|w| w.as_str().map(String::from))
            .take(200)
            .collect();
    }
    state.lock().map_err(err)?.id = id;
    let mut run = || -> Result<()> {
        let start = Instant::now();
        state.lock().map_err(err)?.start = Some(start);
        let mut coach = Coach::new(req);
        let client_mode = req["settings"]["mode"] == "client";
        if client_mode {
            state.lock().map_err(err)?.client = Some(coach::Client::default());
        }
        if coach.enabled() || client_mode {
            for track in &mut stream.tracks {
                track.shorten_turns();
            }
        }
        let hour = demo && req["hour"] == true;
        let mut guard = Guard::new(&req["settings"]);
        let mut paused = false;
        let mut seen = [false; 2];
        let mut pair = macos::device_pair();
        let mut last_frame = [0.; 2];
        let mut checked = -1.;
        let mut painted = -1.;
        loop {
            let elapsed = start.elapsed().as_secs_f64();
            let controls = macos::controls();
            let action = guard.step(elapsed, stream.tracks[1].last_voice, &controls);
            let stop = state.lock().map_err(err)?.stop
                || Menu.stopped()
                || matches!(action, Action::Stop)
                || demo && elapsed >= if hour { 3600. } else { 120. };
            let mut notice = String::new();
            if stop || matches!(action, Action::Pause) {
                if !paused {
                    coach.clear();
                    if !demo {
                        macos::suspend();
                        stream.tick(&CoreAudio, true)?;
                    }
                    paused = true;
                    macos::pause(true);
                    let mut s = state.lock().map_err(err)?;
                    let n = s.rows.len();
                    s.rows.extend_from_slice(&stream.segments[n..]);
                    s.paused = true;
                    if let Some(client) = &mut s.client {
                        client.latest = None;
                    }
                    s.coach["state"] = json!("paused");
                    s.coach["visible"] = json!(false);
                    s.levels = [0.; 2];
                }
                if stop {
                    break;
                }
                if elapsed - painted >= 0.3 {
                    painted = elapsed;
                    Menu.update(
                        2,
                        [
                            &format!(
                                "{title}   {:02}:{:02}",
                                elapsed as u64 / 60,
                                elapsed as u64 % 60
                            ),
                            "En pause",
                            "Reprendre ou arrêter",
                            &file.to_string_lossy(),
                        ],
                    );
                }
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            if paused {
                if !demo {
                    macos::restart()?;
                }
                for track in &mut stream.tracks {
                    track.resume_at(elapsed);
                }
                last_frame = [elapsed; 2];
                paused = false;
                state.lock().map_err(err)?.paused = false;
            }
            match action {
                Action::Warn(left) => notice = format!("⚠ {left}s"),
                Action::Present(left) => notice = format!("Présentation {left}s"),
                _ => {}
            }
            let before = stream.segments.len();
            if !demo && elapsed - checked > 0.5 {
                checked = elapsed;
                let current = macos::device_pair();
                if current != pair || last_frame.iter().any(|&time| elapsed - time > 1.5) {
                    Menu.update(2, [&title, "Reconnexion…", "", &file.to_string_lossy()]);
                    if macos::restart().is_ok() {
                        pair = current;
                        last_frame = [elapsed; 2];
                    }
                }
            }
            if demo {
                let phrases: &[(f64, Speaker, &str)] =
                    if client_mode || req["settings"]["mode"] == "local" {
                        &[
                            (1., Speaker::Them, "Quel budget et qui le valide ?"),
                            (
                                4.,
                                Speaker::Me,
                                "Notre équipe a une approche très créative.",
                            ),
                            (
                                17.,
                                Speaker::Me,
                                "La direction valide quarante mille euros.",
                            ),
                        ]
                    } else {
                        &[
                            (
                                1.,
                                Speaker::Them,
                                "Le budget prévu est de quarante mille euros.",
                            ),
                            (4., Speaker::Them, "La signature est prévue vendredi."),
                        ]
                    };
                let index = stream.segments.len();
                let scheduled = if hour {
                    let (time, speaker, phrase) = phrases[index % phrases.len()];
                    Some((time + 30. * (index / phrases.len()) as f64, speaker, phrase))
                } else {
                    phrases.get(index).copied()
                };
                if let Some((time, speaker, phrase)) = scheduled
                    && elapsed >= time
                {
                    if hour && speaker == Speaker::Them {
                        stream.tracks[1].last_voice = elapsed;
                    }
                    let raw = phrase.to_owned();
                    let seg = Segment {
                        id: index as u64 + 1,
                        speaker,
                        t_start: elapsed - 1.,
                        t_end: elapsed,
                        text: raw.clone(),
                        raw,
                    };
                    stream.store.append(&seg)?;
                    stream.segments.push(seg);
                }
                seen = [true; 2];
            } else {
                stream.tick(&CoreAudio, false)?;
                for (i, b) in seen.iter_mut().enumerate() {
                    if stream.received(i) {
                        *b = true;
                        last_frame[i] = elapsed;
                    }
                }
            }
            coach.tick(
                start,
                &stream.segments[before..],
                controls.muted,
                elapsed - stream.tracks[0].last_voice < 0.35,
            );
            {
                let mut s = state.lock().map_err(err)?;
                if let Some(client) = &mut s.client {
                    if stream.segments.len() > before {
                        client.latest = Some(Instant::now());
                        if macos::visible_age().is_some() {
                            macos::hint("");
                        }
                    }
                    if controls.muted {
                        client.latest = None;
                    }
                    let state = if controls.muted {
                        "muted"
                    } else if client.poll.is_some_and(|t| t.elapsed().as_secs() < 35) {
                        "active"
                    } else {
                        "waiting"
                    };
                    s.coach = json!({"mode":"client","state":state,"accepted":client.count,"visible":macos::visible_age().is_some()});
                } else {
                    s.coach = coach.status();
                }
                s.ready = seen == [true, true];
                if !s.ready && elapsed > 8. && last_frame.iter().any(|t| elapsed - t > 8.) {
                    return Err(format!(
                        "audio unavailable: me={}, them={}",
                        seen[0], seen[1]
                    ));
                }
                let n = s.rows.len();
                s.rows.extend_from_slice(&stream.segments[n..]);
                s.levels = stream.tracks.each_ref().map(|t| t.level);
                s.warning = (0..2)
                    .find(|&i| {
                        elapsed - stream.tracks[i].last_voice > 60.
                            && elapsed - stream.tracks[1 - i].last_voice < 10.
                    })
                    .map(|i| format!("silent: {}", ["me", "them"][i]));
            }
            if elapsed - painted >= 0.3 {
                painted = elapsed;
                let s = state.lock().map_err(err)?;
                let active = last_frame.iter().all(|&t| elapsed - t < 1.);
                let color = if demo {
                    0
                } else if !active || s.warning.is_some() {
                    2
                } else if s.ready {
                    1
                } else {
                    0
                };
                let label = format!(
                    "{}   {notice} {:02}:{:02}",
                    title,
                    elapsed as u64 / 60,
                    elapsed as u64 % 60
                );
                let levels = format!(
                    "Moi {:.0} dB    Lui {:.0} dB",
                    20. * s.levels[0].max(0.00001).log10(),
                    20. * s.levels[1].max(0.00001).log10()
                );
                let text = if matches!(action, Action::Warn(_)) {
                    "Pause imminente · Prolonger pour continuer".into()
                } else if client_mode {
                    match s.coach["state"].as_str() {
                        Some("active") => "Suivi par le client MCP",
                        Some("muted") => "Discret",
                        _ => "En attente du client MCP",
                    }
                    .into()
                } else {
                    coach.label()
                };
                Menu.update(color, [&label, &levels, &text, &file.to_string_lossy()]);
            }

            thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    };
    if demo {
        return run();
    }
    let mut result = Ok(());
    macos::capture(|| result = run())?;
    result
}

pub fn serve(demo: bool) -> Result<()> {
    let dir = root(demo)?;
    let lock = fs::File::create(dir.join("server.lock")).map_err(err)?;
    lock.try_lock().map_err(err)?;
    let path = socket(&dir);
    if path.exists() {
        fs::remove_file(&path).map_err(err)?
    }
    let listener = UnixListener::bind(&path).map_err(err)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(err)?;
    listener.set_nonblocking(true).map_err(err)?;
    let state = Shared::default();
    let began = Instant::now();
    let mut started = false;
    let mut clients = vec![];
    loop {
        if state.lock().map_err(err)?.done || !started && began.elapsed() > Duration::from_secs(15)
        {
            break;
        }
        if let Ok((mut client, _)) = listener.accept() {
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .map_err(err)?;
            let mut line = String::new();
            if BufReader::new(&client).read_line(&mut line).is_err() {
                continue;
            }
            let Ok(req) = serde_json::from_str::<V>(&line) else {
                continue;
            };
            if !started && req["name"] == "start" && req["arguments"]["consent_confirmed"] == true {
                started = true;
                let (shared, root, params) = (state.clone(), dir.clone(), req.clone());
                thread::spawn(move || {
                    let result = record(&shared, &root, &params, demo);
                    if let Ok(mut s) = shared.lock() {
                        s.error = result.err();
                        if s.error.is_some() {
                            Menu.update(2, ["Oreillette", "Erreur de démarrage", "", ""]);
                        }
                        s.done = true;
                        if s.coach.is_object() {
                            s.coach["state"] = json!("stopped");
                            s.coach["visible"] = json!(false);
                        }
                    }
                });
            }
            let (shared, root) = (state.clone(), dir.clone());
            clients.push(thread::spawn(move || {
                let answer = respond(&shared, &req, &root);
                if let Ok(msg) = serde_json::to_string(&answer) {
                    let _ = writeln!(client, "{msg}");
                }
            }));
            clients.retain(|t| !t.is_finished());
        } else {
            thread::sleep(Duration::from_millis(30));
        }
    }
    fs::remove_file(path).map_err(err)?;
    for t in clients {
        let _ = t.join();
    }
    Ok(())
}
#[test]
fn replay() {
    let rows: Vec<Segment> = (1..=3)
        .map(|id| Segment {
            id,
            speaker: Speaker::Me,
            t_start: 0.,
            t_end: 1.,
            text: String::new(),
            raw: String::new(),
        })
        .collect();
    let first = page(&rows, 0, 2).expect("first page");
    assert_eq!(first["cursor"], 2);
    assert_eq!(first["has_more"], true);
    assert_eq!(
        page(&rows, 2, 2).expect("last page")["segments"][0]["id"],
        3
    );
    assert!(page(&rows, 4, 2).is_err());
}

pub fn purge(age: &str) -> Result<()> {
    let days = age
        .strip_suffix('d')
        .and_then(|n| n.parse::<u64>().ok())
        .filter(|d| *d > 0)
        .ok_or("expected positive duration like 30d")?;
    let _lock = crate::models::gate()?;
    let threshold = Duration::from_secs(days.checked_mul(86400).ok_or("invalid age")?);
    let mut count = 0;
    for entry in fs::read_dir(root(false)?.join("sessions")).map_err(err)? {
        let entry = entry.map_err(err)?;
        if entry.path().extension().is_some_and(|s| s == "jsonl")
            && entry.file_type().map_err(err)?.is_file()
            && entry
                .metadata()
                .map_err(err)?
                .modified()
                .map_err(err)?
                .elapsed()
                .is_ok_and(|age| age > threshold)
        {
            fs::remove_file(entry.path()).map_err(err)?;
            count += 1;
        }
    }
    eprintln!("{count} transcripts removed");
    Ok(())
}
