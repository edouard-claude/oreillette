mod coach;
mod language;
use live::Transcriber;
mod domain;
mod live;
mod macos;
mod mcp;
mod models;
mod service;
use std::{
    process::Command,
    time::{Duration, Instant},
};

fn wav(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("expected WAV".into());
    }
    let mut chunks = &bytes[12..];
    let mut valid = false;
    while chunks.len() >= 8 {
        let size = u32::from_le_bytes([chunks[4], chunks[5], chunks[6], chunks[7]]) as usize;
        let data = chunks.get(8..8 + size).ok_or("truncated WAV")?;
        match &chunks[..4] {
            b"fmt " => {
                valid = data.starts_with(&[1, 0, 1, 0, 128, 62, 0, 0, 0, 125, 0, 0, 2, 0, 16, 0])
            }
            b"data" if valid => {
                return Ok(data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
                    .collect());
            }
            _ => {}
        }
        chunks = chunks.get(8 + size + size % 2..).ok_or("missing padding")?;
    }
    Err("expected mono PCM16 WAV at 16000 Hz".into())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    match mode.as_deref() {
        Some("replay") => return coach::replay(args.collect()),
        Some("model") if args.next().as_deref() == Some("list") => {
            println!("{}", models::list()?);
            return Ok(());
        }
        Some("purge") if args.next().as_deref() == Some("--older-than") => {
            return service::purge(&args.next().ok_or("missing duration")?);
        }
        Some("setup") => return models::setup(),
        Some("mcp") => return mcp::run(false),
        Some("demo-mcp") => return mcp::run(true),
        Some("serve") => return macos::with_menu(|| service::serve(false)),
        Some("serve-demo") => return macos::with_menu(|| service::serve(true)),
        _ => {}
    }
    let model = macos::Parakeet {
        language: std::ffi::CString::new(language::configured()?).map_err(|e| e.to_string())?,
        path: macos::model()?,
    };
    match mode.as_deref() {
        Some("file") => {
            let data =
                std::fs::read(args.next().ok_or("missing WAV")?).map_err(|e| e.to_string())?;
            let audio = wav(&data)?;
            let start = Instant::now();
            eprintln!("{} ({:?})", model.decode(&audio)?, start.elapsed());
        }
        Some("video-test") => live::test_video(&model, args.next().ok_or("missing video")?)?,
        Some("probe") => {
            let tracks = macos::capture(|| {
                eprintln!("CAPTURE START 30s");
                let start = Instant::now();
                std::thread::sleep(Duration::from_secs(3));
                let speech=Command::new("say").args(["-v","Audrey (Premium)","Bonjour, nous avons rendez-vous demain à dix-sept heures pour discuter du budget marketing."]).spawn();
                std::thread::sleep(Duration::from_secs(30).saturating_sub(start.elapsed()));
                if let Ok(mut child) = speech {
                    let _ = child.try_wait();
                }
            })?;
            eprintln!("CAPTURE END");
            let mut valid = true;
            for (name, samples) in ["me", "them"].into_iter().zip(tracks) {
                let peak = samples.iter().copied().map(f32::abs).fold(0., f32::max);
                eprintln!(
                    "{name}: {:.2}s peak={peak:.5}",
                    samples.len() as f32 / 16000.
                );
                let mut words = 0;
                for part in samples.chunks(160000) {
                    if part.iter().any(|x| x.abs() > 0.002) {
                        let text = model.decode(part)?;
                        words += text.split_whitespace().count();
                        if name == "them" {
                            eprintln!("{text}");
                        }
                    }
                }
                eprintln!("{name}: {words} words");
                valid &= words > 0 && samples.len() > 440000;
            }
            if !valid {
                return Err("incomplete or silent track".into());
            }
        }
        _ => return Err("usage: oreillette file test.wav | probe".into()),
    }
    Ok(())
}
#[test]
fn rejects_bad_input() {
    assert!(wav(b"RIFF").is_err());
    assert!(wav(b"RIFF0000WAVEdata9999").is_err());
}

#[test]
fn reads_pcm_after_metadata() {
    let mut input = b"RIFF0000WAVEfmt \x10\0\0\0".to_vec();
    input.extend([1, 0, 1, 0, 128, 62, 0, 0, 0, 125, 0, 0, 2, 0, 16, 0]);
    input.extend(b"JUNK\x01\0\0\0X\0data\x02\0\0\0\0\x80");
    assert_eq!(wav(&input), Ok(vec![-1.]));
}
