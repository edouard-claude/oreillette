use super::{Policy, Reply, config, provider};
use crate::domain::{Segment, Speaker};
use serde_json::{Value, json};
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
pub fn replay(args: Vec<String>) -> Result<(), String> {
    let arg = |key: &str| args.windows(2).find(|a| a[0] == key).map(|a| a[1].as_str());
    let path = arg("--input").ok_or("--input required")?;
    let real = match (
        arg("--clock").unwrap_or("virtual"),
        arg("--provider").unwrap_or("fixture"),
    ) {
        ("virtual", "fixture") => false,
        ("real", "local") => true,
        _ => return Err("expected virtual + fixture or real + local".into()),
    };
    let cfg = if real {
        config(&Value::Null)?
    } else {
        Value::Null
    };
    let mut policy = Policy::default();
    let mut now: f64 = 0.;
    let mut latencies = vec![];
    let mut rows = 0;
    let start = Instant::now();
    for line in std::fs::read_to_string(path)
        .map_err(|e| e.to_string())?
        .lines()
    {
        let row: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let s: Segment = serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
        now = now.max(s.t_end);
        if real {
            std::thread::sleep(Duration::from_secs_f64(now).saturating_sub(start.elapsed()));
            now = start.elapsed().as_secs_f64();
        }
        rows += 1;
        policy.ingest(&s, now);
        let Some(job) = policy.job(now, arg("--brief").unwrap_or_default()) else {
            continue;
        };
        let output = if real {
            provider::request(&cfg, job.data.clone(), &AtomicBool::new(false))
        } else if row["failure"] == true {
            Err("fixture")
        } else {
            Ok(row
                .get("reply")
                .cloned()
                .unwrap_or(json!({"action":"silence"}))
                .to_string())
        };
        let end = if real {
            start.elapsed().as_secs_f64()
        } else {
            now + row["delay"].as_f64().unwrap_or_default()
        };
        let decision = output
            .map_err(|_| "provider")
            .and_then(|v| serde_json::from_str::<Reply>(&v).map_err(|_| "schema"))
            .and_then(|reply| policy.decide(&job, reply, end, s.speaker == Speaker::Me));
        let mut event = json!({"id":s.id,"audio_end":s.t_end,"available":now,"decision":job.at,"inference_start":now,"inference_end":end});
        match decision {
            Ok((kind, _)) => {
                event["show"] = json!(kind);
                event["display"] = json!(end);
                latencies.push(end - now);
            }
            Err(reason) => {
                policy.reject(reason);
                event["reject"] = json!(reason);
            }
        }
        println!("{event}");
    }
    latencies.sort_by(f64::total_cmp);
    let pct = |n: usize| latencies.get((latencies.len() * n).div_ceil(100).saturating_sub(1));
    println!(
        "{}",
        json!({"clock":if real{"real"}else{"virtual"},"segments":rows,"displays":policy.displays,"rejected":policy.rejected,"coach_p50_s":pct(50),"coach_p95_s":pct(95)})
    );
    if real && policy.displays == 0 {
        return Err("no hints displayed".into());
    }
    Ok(())
}
