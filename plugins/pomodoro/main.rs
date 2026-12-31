//! One focus session per host process. Use a monotonic deadline, never count ticks.
use std::{
    io::{self, BufRead, Write},
    sync::mpsc,
    time::{Duration, Instant},
};
struct Timer {
    duration: Duration,
    remaining: Duration,
    started: Option<Instant>,
}
impl Timer {
    fn new(minutes: u64) -> Self {
        let duration = Duration::from_secs(minutes.clamp(1, 180) * 60);
        Self {
            duration,
            remaining: duration,
            started: None,
        }
    }
    fn update(&mut self, now: Instant, cmd: &str) {
        if let Some(start) = self.started {
            self.remaining = self
                .remaining
                .saturating_sub(now.saturating_duration_since(start));
            self.started = (!self.remaining.is_zero()).then_some(now);
        }
        match cmd {
            "short" | "long" => {
                *self = Self::new(if cmd == "short" { 5 } else { 15 });
                self.started = Some(now);
            }
            "toggle" if self.started.is_some() => self.started = None,
            "toggle" => {
                if self.remaining.is_zero() {
                    self.remaining = self.duration;
                }
                self.started = Some(now);
            }
            "reset" => {
                self.remaining = self.duration;
                self.started = None;
            }
            _ => {}
        }
    }
    fn state(&self) -> (u64, bool) {
        (
            self.remaining.as_millis().div_ceil(1000) as u64,
            self.started.is_some(),
        )
    }
}
fn main() -> io::Result<()> {
    let mut timer = Timer::new(
        std::env::args()
            .nth(1)
            .and_then(|v| v.parse().ok())
            .unwrap_or(25),
    );
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut last = None;
    loop {
        let state = timer.state();
        if last != Some(state) {
            println!("{} {}", state.0, u8::from(state.1));
            io::stdout().flush()?;
            last = Some(state);
        }
        let command = match rx.recv_timeout(if state.1 {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(3600)
        }) {
            Ok(v) => v,
            Err(mpsc::RecvTimeoutError::Timeout) => String::new(),
            Err(_) => break,
        };
        timer.update(Instant::now(), command.trim());
    }
    Ok(())
}
#[test]
fn pause_resume_complete_and_reset() {
    let mut t = Timer::new(1);
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    t.update(start, "toggle");
    t.update(at(20), "toggle");
    t.update(at(80), "");
    assert_eq!(t.state(), (40, false));
    t.update(at(90), "toggle");
    t.update(at(140), "");
    assert_eq!(t.state(), (0, false));
    t.update(at(141), "toggle");
    assert_eq!(t.state(), (60, true));
    t.update(at(151), "reset");
    assert_eq!(t.state(), (60, false));
}

#[test]
fn presets_start_new_intervals() {
    let mut t = Timer::new(42);
    let now = Instant::now();
    t.update(now, "short");
    assert_eq!(t.state(), (300, true));
    t.update(now, "long");
    assert_eq!(t.state(), (900, true));
}
