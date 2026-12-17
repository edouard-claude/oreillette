pub mod guard;
mod policy;
mod provider;
mod replay;
mod timing;
use crate::{domain::Segment, macos};
use policy::{Job, Policy, Reply};
pub use replay::replay;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Instant,
};

pub fn config(args: &Value) -> Result<Value, String> {
    if args
        .get("brief")
        .is_some_and(|s| s.as_str().is_none_or(|b| b.chars().count() > 2000))
    {
        return Err("invalid brief (max 2000)".into());
    }
    let mut cfg = json!({});
    for key in [
        "URL",
        "MODEL",
        "TIMEOUT_MS",
        "FIRST_S",
        "IDLE_S",
        "GRACE_S",
        "FINISH_S",
        "PRESENT_S",
    ] {
        if let Ok(v) = std::env::var(format!("OREILLETTE_COACH_{key}")) {
            cfg[key] = json!(v);
        }
    }
    let mode = args
        .get("coach")
        .map(|v| v.as_str().unwrap_or("").to_owned())
        .or_else(|| std::env::var("OREILLETTE_COACH").ok());
    if let Some(mode) = mode {
        if !matches!(mode.as_str(), "client" | "local" | "off") {
            return Err("expected coach client, local or off".into());
        }
        cfg["mode"] = json!(mode);
    }
    Ok(cfg)
}

struct Flight {
    job: Job,
    cancel: Arc<AtomicBool>,
    worker: JoinHandle<(f64, Result<String, &'static str>, f64)>,
}
pub struct Coach {
    policy: Policy,
    config: Value,
    brief: String,
    enabled: bool,
    muted: bool,
    check: bool,
    flight: Option<Flight>,
    error: Option<&'static str>,
    retry: f64,
    timing: timing::Timing,
}
impl Coach {
    pub fn new(req: &Value) -> Self {
        let config = req["settings"].clone();
        let enabled = config["mode"]
            .as_str()
            .map_or_else(macos::profile, |v| v == "local");
        Self {
            enabled,
            brief: req["arguments"]["brief"]
                .as_str()
                .unwrap_or_default()
                .into(),
            config,
            policy: Policy::default(),
            muted: false,
            check: true,
            flight: None,
            error: None,
            retry: 0.,
            timing: timing::Timing::default(),
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn status(&self) -> Value {
        let p = &self.policy;
        json!({"mode":if self.enabled{"local"}else{"off"},"state":if !self.enabled{"off"}else if self.muted{"muted"}else if self.error.is_some(){"unavailable"}else if self.check{"checking"}else{"active"},"last_error":self.error,"candidates":p.candidates,"displays":self.timing.count,"visible":macos::visible_age().is_some(),"last_trace":self.timing.last,"latency":self.timing.summary,"rejections":p.rejected})
    }
    pub fn label(&self) -> String {
        if !self.enabled {
            "Transcription seule".into()
        } else if self.muted {
            "Discret".into()
        } else if let Some(e) = self.error {
            format!("Transcription seule · {e}")
        } else if self.check {
            "Vérification du coach…".into()
        } else {
            "Coach local".into()
        }
    }
    pub fn clear(&mut self) {
        if let Some(f) = &self.flight {
            f.cancel.store(true, Ordering::Release)
        }
        self.timing.pending = None;
        self.policy.reset();
        macos::hint("");
    }
    pub fn tick(&mut self, start: Instant, segments: &[Segment], muted: bool, speaking: bool) {
        if !self.enabled {
            return;
        }
        if self.muted != muted {
            self.muted = muted;
            self.clear();
        }
        if muted {
            return;
        }
        let now = start.elapsed().as_secs_f64();
        if let Some(age) = macos::visible_age() {
            self.timing.observe(now - age);
        }
        for s in segments {
            let visible = self.policy.until > now;
            self.policy.ingest(s, now);
            if visible && self.policy.until == 0. {
                macos::hint("")
            }
        }
        if self.flight.as_ref().is_some_and(|f| f.worker.is_finished())
            && let Some(f) = self.flight.take()
        {
            let (begin, response, end) =
                f.worker.join().unwrap_or((now, Err("erreur interne"), now));
            let result = response
                .and_then(|s| serde_json::from_str::<Reply>(&s).map_err(|_| "format invalide"));
            if !f.cancel.load(Ordering::Acquire) {
                match result {
                    Err(e) => {
                        self.error = Some(e);
                        self.retry = now + 30.;
                        self.policy.reject("provider");
                    }
                    Ok(Reply::Hint { .. }) if f.job.data.is_null() => {
                        self.error = Some("contrôle invalide");
                        self.retry = now + 30.;
                        self.policy.reject("probe");
                    }
                    Ok(reply) => {
                        self.error = None;
                        self.check = false;
                        if !f.job.data.is_null() {
                            match self.policy.decide(&f.job, reply, now, speaking) {
                                Ok((kind, text)) => {
                                    let p = &self.policy;
                                    let trigger = if kind == policy::Kind::Refocus {
                                        p.trigger()
                                    } else {
                                        p.audio
                                    };
                                    self.timing.pending =
                                        Some([p.audio, p.available, trigger, f.job.at, begin, end]);
                                    macos::hint(&text)
                                }
                                Err(reason) => self.policy.reject(reason),
                            }
                        }
                    }
                }
            }
        }
        if self.flight.is_some() || now < self.retry {
            return;
        }
        let job = if self.check || self.error.is_some() {
            Job {
                data: Value::Null,
                generation: 0,
                at: now,
            }
        } else if let Some(job) = self.policy.job(now, &self.brief) {
            job
        } else {
            return;
        };
        let data = if job.data.is_null() {
            json!({"recent":[],"topic_id":"q0","refocus_allowed":false})
        } else {
            job.data.clone()
        };
        // The session owns cancellation, the worker observes it during HTTP.
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let config = self.config.clone();
        let worker = thread::spawn(move || {
            let begin = start.elapsed().as_secs_f64();
            let result = provider::request(&config, data, &flag);
            (begin, result, start.elapsed().as_secs_f64())
        });
        self.flight = Some(Flight {
            job,
            cancel,
            worker,
        });
    }
}
impl Drop for Coach {
    fn drop(&mut self) {
        self.clear();
        if let Some(f) = self.flight.take() {
            let _ = f.worker.join();
        }
    }
}

#[derive(Default)]
pub struct Client {
    pub poll: Option<Instant>,
    pub latest: Option<Instant>,
    shown: std::collections::VecDeque<(Instant, usize)>,
    pub count: u64,
}
impl Client {
    pub fn submit(&mut self, args: &Value, cursor: usize) -> Result<(), String> {
        let text = args["text"].as_str().ok_or("text required")?;
        policy::validate_line(text)?;
        if cursor == 0
            || args["cursor"] != cursor
            || self.latest.is_none_or(|t| t.elapsed().as_secs() >= 15)
        {
            return Err("stale cursor".into());
        }
        self.shown.retain(|(t, _)| t.elapsed().as_secs() < 60);
        if self.shown.len() >= 2
            || self
                .shown
                .back()
                .is_some_and(|(t, c)| *c == cursor || t.elapsed().as_secs() < 20)
        {
            return Err("rate limited".into());
        }
        macos::hint(text);
        self.shown.push_back((Instant::now(), cursor));
        self.count += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Speaker;
    fn row(id: u64, t: f64, speaker: Speaker, text: &str) -> Segment {
        Segment {
            id,
            speaker,
            t_start: t - 1.,
            t_end: t,
            text: text.into(),
            raw: text.into(),
        }
    }
    fn candidate(id: u64, answer: u64) -> Reply {
        Reply::Hint {
            kind: policy::Kind::Refocus,
            text: "Qui valide le budget ?".into(),
            evidence_ids: vec![id, answer],
            topic_id: format!("q{id}"),
        }
    }
    #[test]
    fn autonomous_timer_and_return() {
        let mut p = Policy::default();
        p.ingest(
            &row(1, 1., Speaker::Them, "Quel budget et qui valide ?"),
            1.,
        );
        p.ingest(
            &row(2, 4., Speaker::Me, "Le budget reste une question complexe."),
            4.,
        );
        let first = p.job(4., "").unwrap();
        assert_eq!(p.decide(&first, candidate(1, 2), 4., true), Err("early"));
        assert!(p.job(14.99, "").is_none());
        let due = p.job(15., "").unwrap();
        assert_eq!(p.decide(&due, candidate(1, 99), 15., true), Err("evidence"));
        assert!(p.decide(&due, candidate(1, 2), 15., true).is_ok());
        assert_eq!(p.decide(&due, candidate(1, 2), 15., true), Err("duplicate"));
        assert_eq!(p.until, 19.);
        p.ingest(
            &row(3, 16., Speaker::Me, "La direction valide les 500 euros."),
            16.,
        );
        assert_eq!(p.until, 0.);
        assert_eq!(p.decide(&due, candidate(1, 2), 16., true), Err("stale"));
        p.reset();
        assert!(p.job(17., "").is_none());
    }
    #[test]
    fn two_hours_no_reader() {
        let mut p = Policy::default();
        let mut guard = guard::Guard::new(&Value::Null);
        let controls = macos::Controls {
            paused: false,
            extend: false,
            muted: false,
            presenting: false,
        };
        for i in 1..=7200 {
            let now = i as f64;
            assert!(matches!(
                guard.step(now, now, &controls),
                guard::Action::Run
            ));
            p.ingest(&row(i, now, Speaker::Them, "Qui décide demain ?"), now);
            let job = p.job(now, "").unwrap();
            assert!(job.data["recent"].as_array().unwrap().len() <= 61);
            assert!(job.data["memory"].as_array().unwrap().len() <= 12);
            assert_eq!(
                job.data["recent"].as_array().unwrap().last().unwrap()["id"],
                i
            );
        }
    }
    #[test]
    fn strict_contract() {
        assert!(serde_json::from_str::<Reply>(r#"{"action":"silence","command":"stop"}"#).is_err());
        assert!(serde_json::from_str::<Reply>(r#"{"action":"stop"}"#).is_err());
        assert!(config(&json!({"brief":"a".repeat(2001)})).is_err());
        for host in [
            "localhost",
            "127.0.0.1@site.test",
            "192.168.1.1",
            "127.0.0.1:8080/../x",
            "[::]",
        ] {
            assert!(
                provider::endpoint(&format!("http://{host}:8080/v1/chat/completions")).is_none()
            );
        }
        assert!(provider::endpoint("http://[::1]:8080/v1/chat/completions").is_some());
    }
    #[test]
    fn split_echo_and_short_interruption() {
        let mut p = Policy::default();
        p.ingest(&row(1, 5., Speaker::Me, "sur le projet"), 6.);
        p.ingest(&row(2, 6., Speaker::Me, "Non"), 6.);
        p.ingest(
            &row(3, 6., Speaker::Them, "Un autre exemple sur le projet ?"),
            6.,
        );
        p.ingest(&row(4, 6., Speaker::Me, "Un autre exemple"), 6.);
        let j = p.job(6., "").unwrap();
        assert_eq!(j.data["recent"].as_array().unwrap().len(), 2);
        assert_eq!(j.data["recent"][0]["text"], "Non");
    }
}
