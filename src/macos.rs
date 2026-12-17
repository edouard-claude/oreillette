use std::{
    ffi::{CStr, CString, c_char},
    sync::Mutex,
};
type Sink = extern "C" fn(i32, *const f32, usize, f64, usize);
// The native callbacks are synchronous and the returned UTF-8 strings use strdup.
unsafe extern "C" {
    fn recognize(
        path: *const c_char,
        language: *const c_char,
        samples: *const f32,
        count: usize,
    ) -> *mut c_char;
    fn free(p: *mut std::ffi::c_void);
    fn begin_capture(sink: Sink) -> i32;
    fn finish_capture();
}
pub struct Parakeet {
    pub path: CString,
    pub language: CString,
}
impl crate::live::Transcriber for Parakeet {
    fn decode(&self, samples: &[f32]) -> Result<String, String> {
        // All buffers live through the call. Only the worker invokes the recognizer.
        unsafe {
            let p = recognize(
                self.path.as_ptr(),
                self.language.as_ptr(),
                samples.as_ptr(),
                samples.len(),
            );
            if p.is_null() {
                return Err("ASR allocation failed".into());
            }
            let text = CStr::from_ptr(p).to_string_lossy().into_owned();
            free(p.cast());
            if text.starts_with("ERROR:") {
                return Err(text);
            }
            Ok(text)
        }
    }
}
#[derive(Default)]
struct Track {
    data: Vec<f32>,
    phase: f64,
    sum: f32,
    n: u32,
}
impl Track {
    fn add(&mut self, data: &[f32], rate: f64, channels: usize) {
        for frame in data.chunks_exact(channels) {
            self.sum += frame.iter().sum::<f32>() / channels as f32;
            self.n += 1;
            self.phase += 16000.;
            if self.phase >= rate {
                if self.data.len() < 480000 {
                    self.data.push(self.sum / self.n as f32);
                }
                self.phase -= rate;
                self.n = 0;
                self.sum = 0.;
            }
        }
    }
}
static TRACKS: [Mutex<Option<Track>>; 2] = [Mutex::new(None), Mutex::new(None)];
extern "C" fn receive(i: i32, p: *const f32, n: usize, rate: f64, channels: usize) {
    if !p.is_null()
        && channels > 0
        && let Some(track) = TRACKS.get(i as usize)
        && let Ok(mut guard) = track.lock()
        && let Some(t) = guard.as_mut()
    {
        // Core Audio supplies n initialized floats valid until this callback returns.
        t.add(unsafe { std::slice::from_raw_parts(p, n) }, rate, channels);
    }
}
pub fn capture(run: impl FnOnce()) -> Result<Vec<Vec<f32>>, String> {
    for slot in &TRACKS {
        *slot.lock().map_err(|_| "audio lock")? = Some(Track {
            data: Vec::with_capacity(480000),
            ..Default::default()
        });
    }
    // Native capture owns its devices until finish, including partial startup.
    let status = unsafe { begin_capture(receive) };
    if status == 0 {
        run();
    }
    // Stop both callback sources before draining the buffers.
    unsafe { finish_capture() };
    if status != 0 {
        return Err(format!(
            "capture failed ({status}), check microphone and system audio permissions"
        ));
    }
    TRACKS
        .iter()
        .map(|slot| {
            slot.lock()
                .map_err(|_| "audio lock".to_owned())?
                .take()
                .map(|t| t.data)
                .ok_or("empty track".into())
        })
        .collect()
}
pub use crate::models::find as model;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resamples_across_stereo_packets() {
        let mut track = Track::default();
        for _ in 0..441 {
            track.add(&[0.5; 200], 44100., 2);
        }
        assert_eq!(track.data.len(), 16000);
        assert!(track.data.iter().all(|v| *v == 0.5));
    }
}

pub fn drain(index: usize, buffer: &mut Vec<f32>) {
    buffer.clear();
    if let Ok(mut guard) = TRACKS[index].lock()
        && let Some(track) = guard.as_mut()
    {
        std::mem::swap(buffer, &mut track.data);
    }
}

// AppKit is driven by the main thread. Updates copy all strings before dispatch.
unsafe extern "C" {
    fn menu_run();
    fn menu_exit();
    fn menu_stopped() -> bool;
    fn menu_update(
        color: i32,
        label: *const c_char,
        levels: *const c_char,
        phrase: *const c_char,
        path: *const c_char,
    );
    fn devices() -> u64;
}
pub trait StatusIndicator {
    fn update(&self, color: i32, lines: [&str; 4]);
    fn stopped(&self) -> bool;
}
pub struct Menu;
impl StatusIndicator for Menu {
    fn update(&self, color: i32, lines: [&str; 4]) {
        let fields = lines.map(|s| std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default());
        // The Objective-C shim immediately copies every UTF-8 buffer.
        unsafe {
            menu_update(
                color,
                fields[0].as_ptr(),
                fields[1].as_ptr(),
                fields[2].as_ptr(),
                fields[3].as_ptr(),
            )
        }
    }
    fn stopped(&self) -> bool {
        // Atomic flag in the AppKit adapter.
        unsafe { menu_stopped() }
    }
}
pub fn with_menu(
    worker: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let handle = std::thread::spawn(move || {
        let result = worker();
        // Enqueue termination on the main run loop.
        unsafe { menu_exit() };
        result
    });
    // Only called from main in server mode.
    unsafe { menu_run() };
    handle.join().map_err(|_| "server thread failed")?
}
pub fn device_pair() -> u64 {
    // Reads the current Core Audio input and output device IDs.
    unsafe { devices() }
}
pub fn restart() -> Result<(), String> {
    // Called only from the single worker owning the capture session.
    unsafe {
        finish_capture();
        let code = begin_capture(receive);
        if code != 0 {
            return Err(format!("device restart failed: {code}"));
        }
    }
    Ok(())
}

unsafe extern "C" {
    fn menu_hint(text: *const c_char);
    fn menu_profile() -> bool;
    fn menu_paused() -> bool;
    fn menu_muted() -> bool;
    fn menu_extend() -> bool;
    fn menu_presenting() -> bool;
    fn menu_pause(value: bool);
}
pub fn hint(text: &str) {
    let line = CString::new(text).unwrap_or_default();
    // SAFETY: the main queue receives an owned NSString copy.
    unsafe { menu_hint(line.as_ptr()) }
}
pub fn profile() -> bool {
    // SAFETY: thread-safe defaults read.
    unsafe { menu_profile() }
}
pub struct Controls {
    pub paused: bool,
    pub muted: bool,
    pub extend: bool,
    pub presenting: bool,
}
pub fn controls() -> Controls {
    // SAFETY: atomic menu flags, only the capture worker consumes extend.
    unsafe {
        Controls {
            paused: menu_paused(),
            muted: menu_muted(),
            extend: menu_extend(),
            presenting: menu_presenting(),
        }
    }
}
pub fn pause(value: bool) {
    // SAFETY: atomic flag shared with the main queue.
    unsafe { menu_pause(value) }
}
pub fn suspend() {
    // SAFETY: called serially by the device owner, finish is idempotent.
    unsafe { finish_capture() }
}

pub fn visible_age() -> Option<f64> {
    unsafe extern "C" {
        fn menu_visible_since() -> f64;
    }
    // SAFETY: reads only the panel's atomic monotonic timestamp.
    let age = unsafe { menu_visible_since() };
    (age >= 0.).then_some(age)
}

pub fn blocked() -> bool {
    // SAFETY: only reads atomic flags, without consuming menu commands.
    unsafe { menu_paused() || menu_muted() }
}
