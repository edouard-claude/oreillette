use crate::domain::{Segment, Speaker};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

#[derive(Deserialize, Debug, Serialize, PartialEq, Eq, Copy, Clone)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Refocus,
    Challenge,
    Link,
    Example,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Reply {
    Silence {},
    Hint {
        kind: Kind,
        text: String,
        evidence_ids: Vec<u64>,
        topic_id: String,
    },
}
pub struct Job {
    pub data: Value,
    pub generation: u64,
    pub at: f64,
}
#[derive(Default)]
pub struct Policy {
    recent: Vec<Segment>,
    memory: VecDeque<Segment>,
    question: Option<Segment>,
    answer: Option<f64>,
    due_seen: bool,
    dirty: bool,
    generation: u64,
    shown: VecDeque<(f64, String, Kind)>,
    pub until: f64,
    pub candidates: u64,
    pub displays: u64,
    pub rejected: BTreeMap<&'static str, u64>,
    pub audio: f64,
    pub available: f64,
}
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}
fn duplicate(s: &Segment, rows: &[Segment]) -> bool {
    if s.speaker != Speaker::Me {
        return false;
    }
    let w = words(&s.raw);
    w.len() >= 3
        && rows
            .iter()
            .filter(|r| {
                r.speaker == Speaker::Them
                    && r.t_start <= s.t_end + 0.25
                    && r.t_end + 0.25 >= s.t_start
            })
            .any(|r| {
                let other = words(&r.raw);
                other.windows(w.len()).any(|part| {
                    part.iter().zip(&w).filter(|(a, b)| a == b).count() * 10 >= w.len() * 9
                })
            })
}
fn line(s: &Segment) -> Value {
    json!({"id":s.id,"speaker":s.speaker,"text":s.text.chars().take(640).collect::<String>()})
}
impl Policy {
    pub fn trigger(&self) -> f64 {
        self.answer.map_or(self.audio, |t| self.audio.max(t + 12.))
    }

    pub fn reset(&mut self) {
        self.generation += 1;
        self.recent.clear();
        self.memory.clear();
        self.question = None;
        self.answer = None;
        self.dirty = false;
        self.until = 0.;
    }
    pub fn ingest(&mut self, s: &Segment, now: f64) {
        let w = words(&s.text);
        if w.is_empty()
            || (w.len() <= 2
                && matches!(
                    w[0].as_str(),
                    "oui" | "ok" | "merci" | "bruit" | "hum" | "euh" | "ouais" | "d"
                ))
        {
            return;
        }
        if duplicate(s, &self.recent) {
            return;
        }
        self.recent
            .retain(|r| r.t_end >= now - 60. && !duplicate(r, std::slice::from_ref(s)));
        if s.t_end < now - 60. {
            return;
        }
        // Own bounded snapshots independently of the durable journal.
        self.recent.push(s.clone());
        self.recent
            .sort_by(|a, b| a.t_start.total_cmp(&b.t_start).then(a.id.cmp(&b.id)));
        if self.recent.len() > 64 {
            self.recent.remove(0);
        }
        if self
            .question
            .as_ref()
            .is_some_and(|q| s.t_start - q.t_end > 90.)
        {
            self.question = None;
            self.answer = None;
            self.due_seen = false;
        }
        let question = s.speaker == Speaker::Them
            && (s.text.contains('?')
                || matches!(
                    w[0].as_str(),
                    "comment"
                        | "pourquoi"
                        | "quel"
                        | "quels"
                        | "quelle"
                        | "quelles"
                        | "qui"
                        | "combien"
                        | "quand"
                        | "where"
                        | "how"
                        | "what"
                ));
        if question && self.question.as_ref().is_none_or(|q| q.t_start < s.t_start) {
            self.question = Some(s.clone());
            self.due_seen = false;
        }
        if s.speaker == Speaker::Them
            && (question
                || s.text.contains(['%', '€'])
                || w.iter()
                    .any(|a| matches!(a.as_str(), "risque" | "mais" | "objection" | "impossible")))
        {
            self.memory.push_back(s.clone());
            if self.memory.len() > 12 {
                self.memory.pop_front();
            }
        }
        if let Some(q) = &self.question {
            let first = self
                .recent
                .iter()
                .find(|r| r.speaker == Speaker::Me && r.t_start >= q.t_start && r.t_end >= q.t_end);
            if !self.due_seen {
                self.answer = first.map(|r| r.t_start);
            }
        }
        self.audio = s.t_end;
        self.available = now;
        self.generation += 1;
        self.until = 0.;
        self.dirty |= question
            || w.len() >= 3
            || s.text.contains(|c: char| c.is_ascii_digit())
            || s.speaker == Speaker::Me;
    }
    pub fn job(&mut self, now: f64, brief: &str) -> Option<Job> {
        self.recent.retain(|s| s.t_end >= now - 60.);
        let last = self.recent.last()?;
        let due = self.answer.is_some_and(|t| now >= t + 12.);
        if due && !self.due_seen {
            self.due_seen = true;
            self.dirty = true;
        }
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let topic = format!("q{}", self.question.as_ref().unwrap_or(last).id);
        let dimensions = self.question.as_ref().map(|q| {
            q.text
                .split(['?', ';', ','])
                .flat_map(|part| part.split(" et "))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(6)
                .collect::<Vec<_>>()
        });
        let data = json!({"dimensions":dimensions,"brief":brief,"topic_id":topic,"refocus_allowed":due,"question":self.question.as_ref().map(line),
 "memory":self.memory.iter().filter(|r|!self.recent.iter().any(|s|s.id==r.id)).map(line).collect::<Vec<_>>(),
 "recent":self.recent.iter().map(line).collect::<Vec<_>>()});
        Some(Job {
            data,
            generation: self.generation,
            at: now,
        })
    }
    pub fn reject(&mut self, reason: &'static str) {
        *self.rejected.entry(reason).or_default() += 1;
    }
    pub fn decide(
        &mut self,
        job: &Job,
        reply: Reply,
        now: f64,
        speaking: bool,
    ) -> Result<(Kind, String), &'static str> {
        if job.generation != self.generation || now - job.at > 2. {
            return Err("stale");
        }
        let Reply::Hint {
            kind,
            text,
            evidence_ids,
            topic_id,
        } = reply
        else {
            return Err("silence");
        };
        self.candidates += 1;
        if job.data["topic_id"] != topic_id {
            return Err("topic");
        }
        let known = |id: &u64| {
            ["memory", "recent"].iter().any(|key| {
                job.data[key]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|s| s["id"] == *id))
            }) || job.data["question"]["id"] == *id
        };
        if evidence_ids.is_empty()
            || !evidence_ids.iter().all(known)
            || !self
                .recent
                .iter()
                .rev()
                .take(3)
                .any(|s| evidence_ids.contains(&s.id))
        {
            return Err("evidence");
        }
        if kind == Kind::Refocus
            && (job.data["refocus_allowed"] != true
                || !self
                    .question
                    .as_ref()
                    .is_some_and(|q| evidence_ids.contains(&q.id)))
        {
            return Err("early");
        }
        if kind == Kind::Refocus
            && !self
                .recent
                .iter()
                .any(|r| r.speaker == Speaker::Me && evidence_ids.contains(&r.id))
        {
            return Err("evidence");
        }
        if kind == Kind::Link && !evidence_ids.iter().any(|i| *i != evidence_ids[0]) {
            return Err("link");
        }
        if speaking && kind != Kind::Refocus {
            return Err("speaking");
        }
        validate_line(&text)?;
        if kind == Kind::Challenge && !text.ends_with('?') {
            return Err("format");
        }
        if self
            .shown
            .iter()
            .any(|(_, t, k)| *t == topic_id && *k == kind)
        {
            return Err("duplicate");
        }
        if self.shown.back().is_some_and(|(t, _, _)| now - t < 20.)
            || self
                .shown
                .iter()
                .rev()
                .take_while(|(t, _, _)| now - t < 60.)
                .count()
                >= 2
        {
            return Err("rate");
        }
        self.shown.push_back((now, topic_id, kind));
        if self.shown.len() > 64 {
            self.shown.pop_front();
        }
        self.until = now + 4.;
        self.displays += 1;
        Ok((kind, text))
    }
}

pub(super) fn validate_line(text: &str) -> Result<(), &'static str> {
    if text.trim() != text
        || text.chars().count() > 52
        || !(3..=7).contains(
            &text
                .split_whitespace()
                .filter(|s| s.contains(char::is_alphanumeric))
                .count(),
        )
        || text.contains(char::is_control)
        || text.contains(['✅', '❌', '\u{2028}', '\u{2029}'])
        || words(text)
            .iter()
            .any(|w| matches!(w.as_str(), "vrai" | "faux"))
    {
        return Err("format");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn question(id: u64, t: f64) -> Segment {
        let text = "Quelle garantie pour la livraison ?".to_owned();
        Segment {
            id,
            speaker: Speaker::Them,
            t_start: t - 1.,
            t_end: t,
            raw: text.clone(),
            text,
        }
    }
    fn challenge(id: u64) -> Reply {
        Reply::Hint {
            kind: Kind::Challenge,
            text: "Quelle marge par colis ?".into(),
            topic_id: format!("q{id}"),
            evidence_ids: vec![id],
        }
    }
    #[test]
    fn rolling_window_and_memory() {
        let mut p = Policy::default();
        for (id, t, expected) in [
            (1, 1., Ok(())),
            (2, 10., Err("rate")),
            (3, 21., Ok(())),
            (4, 42., Err("rate")),
            (5, 61., Ok(())),
        ] {
            p.ingest(&question(id, t), t);
            let job = p.job(t, "").unwrap();
            assert_eq!(
                p.decide(&job, challenge(id), t, false).map(|_| ()),
                expected
            );
        }
        p.ingest(&question(6, 481.), 481.);
        let job = p.job(481., "").unwrap();
        assert_eq!(job.data["memory"][0]["id"], 1);
        assert_eq!(job.data["recent"].as_array().unwrap().len(), 1);
        assert_eq!(p.decide(&job, challenge(6), 481., true), Err("speaking"));
        assert_eq!(p.decide(&job, challenge(1), 481., false), Err("topic"));
        assert_eq!(p.decide(&job, challenge(6), 483.1, false), Err("stale"));
    }
}
