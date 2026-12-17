use serde_json::{Value, json};
use std::collections::VecDeque;
#[derive(Default)]
pub struct Timing {
    pub pending: Option<[f64; 6]>,
    pub last: Value,
    pub count: u64,
    samples: VecDeque<[f64; 3]>,
    pub summary: Value,
}
impl Timing {
    pub fn observe(&mut self, display: f64) {
        let Some([audio, available, trigger, decision, begin, end]) = self.pending.take() else {
            return;
        };
        if display < decision - 0.01 {
            return;
        }
        self.last = json!({"audio_end":audio,"available":available,"trigger":trigger,"decision":decision,"inference_start":begin,"inference_end":end,"display":display});
        self.count += 1;
        self.samples.push_back([
            (available - audio).max(0.),
            (display - available.max(trigger)).max(0.),
            (display - trigger).max(0.),
        ]);
        if self.samples.len() > 360 {
            self.samples.pop_front();
        }
        let stats = |i: usize| {
            let mut values: Vec<_> = self.samples.iter().map(|s| s[i]).collect();
            values.sort_by(f64::total_cmp);
            let pct = |p: usize| values[(values.len() * p).div_ceil(100) - 1];
            json!({"p50":pct(50),"p95":pct(95)})
        };
        self.summary =
            json!({"n":self.samples.len(),"asr_s":stats(0),"coach_s":stats(1),"total_s":stats(2)});
    }
}
