use crate::{domain::*, macos};
use std::{
    ffi::CStr,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    process::Command,
    time::{Duration, Instant},
};

pub trait TranscriptStore {
    fn append(&mut self, segment: &Segment) -> Result<(), String>;
}
impl TranscriptStore for std::fs::File {
    fn append(&mut self, segment: &Segment) -> Result<(), String> {
        let mut line = serde_json::to_vec(segment).map_err(|e| e.to_string())?;
        line.push(b'\n');
        self.write_all(&line).map_err(|e| e.to_string())
    }
}
pub trait Transcriber {
    fn decode(&self, samples: &[f32]) -> Result<String, String>;
}
impl Transcriber for CStr {
    fn decode(&self, samples: &[f32]) -> Result<String, String> {
        macos::transcribe(self, samples)
    }
}
pub trait AudioSource {
    fn drain(&self, index: usize, buffer: &mut Vec<f32>);
}
pub struct CoreAudio;
impl AudioSource for CoreAudio {
    fn drain(&self, index: usize, buffer: &mut Vec<f32>) {
        macos::drain(index, buffer)
    }
}

pub struct Stream<'a> {
    pub model: &'a CStr,
    pub store: std::fs::File,
    pub tracks: [Vad; 2],
    buffers: [Vec<f32>; 2],
    pub segments: Vec<Segment>,
    pub glossary: Vec<String>,
}
impl<'a> Stream<'a> {
    pub fn new(model: &'a CStr, file: &std::path::Path) -> Result<Self, String> {
        let store = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(file)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            model,
            store,
            tracks: Default::default(),
            buffers: std::array::from_fn(|_| Vec::with_capacity(480000)),
            segments: vec![],
            glossary: vec![],
        })
    }
    pub fn received(&self, i: usize) -> bool {
        !self.buffers[i].is_empty()
    }
    pub fn tick(&mut self, source: &impl AudioSource, flush: bool) -> Result<(), String> {
        for (i, speaker) in [(1, Speaker::Them), (0, Speaker::Me)] {
            source.drain(i, &mut self.buffers[i]);
            for phrase in self.tracks[i].feed(&self.buffers[i], flush) {
                let raw = self.model.decode(&phrase.samples)?;
                if raw.trim().is_empty() {
                    continue;
                }
                let segment = Segment {
                    id: self.segments.len() as u64 + 1,
                    speaker,
                    t_start: phrase.start,
                    t_end: phrase.end,
                    text: correct(&raw, &self.glossary),
                    raw,
                };
                if speaker == Speaker::Me
                    && self
                        .segments
                        .iter()
                        .rev()
                        .take(10)
                        .any(|s| echo(s, &segment))
                {
                    continue;
                }
                self.store.append(&segment)?;
                self.segments.push(segment);
            }
        }
        Ok(())
    }
}

pub fn test_video(model: &CStr, video: String) -> Result<(), String> {
    model.decode(&[0.; 16000])?;
    let file = std::env::temp_dir().join(format!("oreillette-test-{}.jsonl", std::process::id()));
    let mut stream = Stream::new(model, &file)?;
    let mut result = Err("no system transcription".to_owned());
    let capture = macos::capture(|| {
        let start = Instant::now();
        eprintln!("LIVE START");
        let mut player = Command::new("/opt/homebrew/bin/ffplay")
            .args(["-loglevel", "error", "-autoexit", "-x", "320", &video])
            .spawn();
        while start.elapsed() < Duration::from_secs(30) {
            let index = stream.segments.len();
            if let Err(e) = stream.tick(&CoreAudio, false) {
                result = Err(e);
                break;
            }
            for s in &stream.segments[index..] {
                if s.speaker == Speaker::Them {
                    let latency = start.elapsed().as_secs_f64() - s.t_end;
                    eprintln!("system lag {latency:.3}s {}", s.text);
                    if s.text.to_lowercase().contains("marketing") && latency < 5. {
                        result = Ok(());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if let Ok(ref mut child) = player {
            let _ = child.kill();
            let _ = child.wait();
        }
    });
    drop(stream);
    std::fs::remove_file(file).map_err(|e| e.to_string())?;
    capture?;
    result
}
