use crate::macos::Controls;
use serde_json::Value;
pub enum Action {
    Run,
    Warn(u64),
    Pause,
    Stop,
    Present(u64),
}
pub struct Guard {
    first: f64,
    idle: f64,
    grace: f64,
    finish: f64,
    limit: f64,
    base: f64,
    last: f64,
    auto: Option<f64>,
    presentation: Option<f64>,
    manual: bool,
}
impl Guard {
    pub fn new(cfg: &Value) -> Self {
        let seconds = |key: &str, default: u32| {
            cfg[key]
                .as_str()
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(default)
                .clamp(1, 86400) as f64
        };
        Self {
            first: seconds("FIRST_S", 120),
            idle: seconds("IDLE_S", 90),
            grace: seconds("GRACE_S", 30),
            finish: seconds("FINISH_S", 60),
            limit: seconds("PRESENT_S", 1800),
            base: 0.,
            last: 0.,
            auto: None,
            presentation: None,
            manual: false,
        }
    }
    pub fn step(&mut self, now: f64, remote: f64, c: &Controls) -> Action {
        if c.paused {
            if let Some(t) = self.auto {
                if now >= t + self.finish {
                    return Action::Stop;
                }
            } else {
                self.manual = true
            }
            return Action::Pause;
        }
        if self.manual || self.auto.take().is_some() || c.extend {
            self.base = now;
            self.manual = false;
            if c.extend {
                self.presentation = None;
            }
        }
        self.last = self.last.max(remote);
        let deadline = if c.presenting {
            *self.presentation.get_or_insert(now) + self.limit
        } else {
            self.presentation = None;
            self.last.max(self.base)
                + if self.last > 0. {
                    self.idle
                } else {
                    self.first
                }
        };
        if now >= deadline + self.grace {
            self.auto = Some(now);
            Action::Pause
        } else if now >= deadline {
            Action::Warn((deadline + self.grace - now).ceil() as u64)
        } else if c.presenting {
            Action::Present((deadline - now).ceil() as u64)
        } else {
            Action::Run
        }
    }
}
#[test]
fn silence() {
    let mut g = Guard::new(&Value::Null);
    let mut c = Controls {
        paused: false,
        muted: false,
        presenting: false,
        extend: false,
    };
    assert!(matches!(g.step(120., 0., &c), Action::Warn(30)));
    assert!(matches!(g.step(121., 121., &c), Action::Run));
    assert!(matches!(g.step(211., 121., &c), Action::Warn(30)));
    assert!(matches!(g.step(241., 121., &c), Action::Pause));
    c.paused = true;
    assert!(matches!(g.step(301., 121., &c), Action::Stop));
    c.paused = false;
    assert!(matches!(g.step(302., 121., &c), Action::Run));
    c.paused = true;
    assert!(matches!(g.step(500., 121., &c), Action::Pause));
}

#[test]
fn presentation_and_extension() {
    let mut g = Guard::new(&Value::Null);
    let mut c = Controls {
        paused: false,
        muted: false,
        presenting: true,
        extend: false,
    };
    assert!(matches!(g.step(1., 0., &c), Action::Present(1800)));
    assert!(matches!(g.step(1801., 0., &c), Action::Warn(30)));
    c.extend = true;
    assert!(matches!(g.step(1810., 0., &c), Action::Present(1800)));
    c.presenting = false;
    c.extend = false;
    assert!(matches!(g.step(1811., 0., &c), Action::Run));
}
