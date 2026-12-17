use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Speaker {
    Me,
    Them,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Segment {
    pub id: u64,
    pub speaker: Speaker,
    pub t_start: f64,
    pub t_end: f64,
    pub text: String,
    pub raw: String,
}
pub struct Phrase {
    pub start: f64,
    pub end: f64,
    pub samples: Vec<f32>,
}
#[derive(Default)]
pub struct Vad {
    clock: usize,
    chunk: Option<usize>,
    pending: Vec<f32>,
    speech: Vec<f32>,
    quiet: usize,
    pub last_voice: f64,
    pub level: f32,
}
impl Vad {
    pub fn shorten_turns(&mut self) {
        self.chunk = Some(80000);
    }
    pub fn resume_at(&mut self, elapsed: f64) {
        *self = Self {
            clock: (elapsed * 16000.) as usize,
            chunk: self.chunk,
            ..Self::default()
        };
    }

    fn take(&mut self) -> Option<Phrase> {
        if self.speech.is_empty() {
            return None;
        }
        let start = (self.clock - self.speech.len()) as f64 / 16000.;
        let end = (self.clock - self.quiet) as f64 / 16000.;
        self.quiet = 0;
        let samples = std::mem::take(&mut self.speech);
        (end - start > 0.12).then_some(Phrase {
            start,
            end,
            samples,
        })
    }
    pub fn feed(&mut self, data: &[f32], flush: bool) -> Vec<Phrase> {
        let mut result = vec![];
        self.level = 0.;
        for &sample in data {
            self.pending.push(sample);
            if self.pending.len() != 320 {
                continue;
            }
            self.clock += 320;
            let rms = (self.pending.iter().map(|x| x * x).sum::<f32>() / 320.).sqrt();
            self.level = self.level.max(rms);
            if rms > 0.003 {
                self.last_voice = self.clock as f64 / 16000.;
                self.quiet = 0;
            } else if self.speech.is_empty() {
                self.pending.clear();
                continue;
            } else {
                self.quiet += 320
            }
            self.speech.append(&mut self.pending);
            if (self.quiet >= 9600 || self.speech.len() >= self.chunk.unwrap_or(240000))
                && let Some(p) = self.take()
            {
                result.push(p);
            }
        }
        if flush && let Some(p) = self.take() {
            result.push(p);
        }
        result
    }
}

pub fn echo(a: &Segment, b: &Segment) -> bool {
    if a.speaker == b.speaker || a.t_start > b.t_end || b.t_start > a.t_end {
        return false;
    }
    let words = |s: &str| {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let x = words(&a.raw);
    let y = words(&b.raw);
    let len = x.len().max(y.len());
    len >= 3 && x.iter().zip(y).filter(|(l, r)| **l == *r).count() * 10 >= len * 9
}

#[test]
fn splits_after_silence_and_at_limit() {
    let mut v = Vad::default();
    assert!(v.feed(&[0.1; 16000], false).is_empty());
    assert_eq!(v.feed(&[0.; 9600], false)[0].end, 1.);
    assert_eq!(v.feed(&vec![0.1; 240000], false).len(), 1);
}

pub fn correct(raw: &str, terms: &[String]) -> String {
    let mut output = String::new();
    for part in raw.split_inclusive(|c: char| !c.is_alphanumeric()) {
        let word = part.trim_end_matches(|c: char| !c.is_alphanumeric());
        let mut matches = terms.iter().filter(|t| {
            if word.eq_ignore_ascii_case(t) {
                return true;
            }
            word.bytes().all(|c| c.is_ascii_alphabetic())
                && t.bytes().all(|c| c.is_ascii_alphabetic())
                && t.len() >= 8
                && t.len() == word.len()
                && t.bytes()
                    .zip(word.bytes())
                    .filter(|(a, b)| !a.eq_ignore_ascii_case(b))
                    .count()
                    == 1
        });
        let first = matches.next();
        if let Some(replacement) = first
            && matches.next().is_none()
        {
            output.push_str(replacement);
            output.push_str(&part[word.len()..]);
        } else {
            output.push_str(part);
        }
    }
    output
}
#[test]
fn conservative_terms() {
    assert_eq!(
        correct("roas, trackinh !", &["ROAS".into(), "tracking".into()]),
        "ROAS, tracking !"
    );
}

#[test]
fn short_turns_and_pause() {
    let mut vad = Vad::default();
    vad.shorten_turns();
    assert_eq!(vad.feed(&vec![0.2; 80000], false)[0].end, 5.);
    vad.resume_at(100.);
    assert_eq!(vad.feed(&vec![0.2; 80000], false)[0].start, 100.);
    assert_eq!(
        correct(
            "Pas de trackinh à 12345678 pour Stripe API, no deal.",
            &["tracking".into(), "12345679".into()]
        ),
        "Pas de tracking à 12345678 pour Stripe API, no deal."
    );
}
