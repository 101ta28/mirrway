use crate::{
    receiver::{Event, Receiver, Source},
    settings::Settings,
};
use session::{Session, State, TIMEOUT};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Listening,
    Pending,
    List,
    Connecting,
    Live,
    Stopping,
    Failed(u32),
    Ended,
}

pub struct Controller {
    pub source: Source,
    pub phase: Phase,
    pub session: Session,
    pub devices: Vec<u32>,
    pub selected: usize,
    pub pin: Option<u32>,
    pub picture: Option<image::RgbaImage>,
    pub revision: u64,
    pub turns: u8,
    pub dropped: u64,
    pub frames: u64,
    pub fps: Option<f32>,
    pub settings: Settings,
    rx: Option<Receiver>,
    id: Option<u64>,
    after_stop: Phase,
    since: Instant,
    measured: Instant,
    start_count: u64,
    last_tick: Instant,
}
impl Controller {
    pub fn new(settings: Settings) -> Self {
        let now = Instant::now();
        Self {
            source: Source::Test,
            phase: Phase::Idle,
            session: Session::default(),
            devices: vec![],
            selected: 0,
            pin: None,
            picture: None,
            revision: 0,
            turns: 0,
            dropped: 0,
            frames: 0,
            fps: None,
            settings,
            rx: None,
            id: None,
            after_stop: Phase::Idle,
            since: now,
            measured: now,
            start_count: 0,
            last_tick: now,
        }
    }
    pub fn active(&self) -> bool {
        self.rx.is_some() || matches!(self.phase, Phase::Pending | Phase::Live)
    }
    pub fn select(&mut self, s: Source) {
        if !self.active() {
            self.source = s;
            self.phase = Phase::Idle;
            self.turns = 0;
            self.frames = 0;
            self.dropped = 0;
            self.fps = None;
        }
    }
    fn stage(&mut self, phase: Phase) {
        self.phase = phase;
        self.since = Instant::now();
    }
    pub fn start(&mut self, fixture: bool) {
        if self.active() {
            return;
        }
        self.frames = 0;
        self.start_count = 0;
        self.fps = None;
        self.dropped = 0;
        self.last_tick = Instant::now();
        if self.source == Source::Test {
            self.id = self.session.request(Instant::now());
            self.stage(Phase::Pending);
        } else if self.settings.enabled {
            match Receiver::start(self.source, &self.settings.name, fixture) {
                Ok(rx) => {
                    self.rx = Some(rx);
                    self.stage(Phase::Starting);
                }
                Err(_) => self.stage(Phase::Failed(10)),
            }
        } else {
            self.stage(Phase::Failed(11))
        }
    }
    pub fn enter(&mut self) {
        if self.phase == Phase::List {
            if self.devices.get(self.selected) != Some(&3) {
                return;
            }
            self.id = self.session.request(Instant::now());
            self.stage(Phase::Connecting);
            self.send(128 + self.selected as u8);
        } else if self.phase == Phase::Pending && self.source == Source::Test {
            self.session.approve(Instant::now());
            if matches!(self.session.state(), State::Streaming(_)) {
                self.stage(Phase::Live)
            } else {
                self.stop(Phase::Failed(12));
            }
        } else if !self.active() {
            self.start(false)
        }
    }
    fn send(&mut self, command: u8) {
        if self.phase != Phase::Stopping
            && self.rx.as_mut().is_some_and(|r| r.send(command).is_err())
        {
            self.stop(Phase::Failed(9));
        }
    }
    pub fn volume(&mut self) {
        if matches!(self.phase, Phase::Live | Phase::Connecting) && self.source != Source::Test {
            self.send(self.settings.gain());
        }
    }
    pub fn stop(&mut self, reason: Phase) {
        self.session.stop();
        self.id = None;
        self.pin = None;
        self.picture = None;
        self.devices.clear();
        self.selected = 0;
        self.revision += 1;
        if let Some(rx) = self.rx.as_mut() {
            rx.stop();
            self.after_stop = reason;
            self.stage(Phase::Stopping);
        } else {
            self.stage(reason);
        }
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::Ready if self.phase == Phase::Starting && self.source == Source::AirPlay => {
                self.stage(Phase::Listening)
            }
            Event::Pin(pin) if self.phase == Phase::Listening => {
                self.pin = Some(pin);
                self.id = self.session.request(Instant::now());
                self.stage(Phase::Pending);
            }
            Event::Pin(pin) if self.phase == Phase::Pending && self.pin.is_some() => {
                // A retry must not extend the original approval deadline.
                self.pin = Some(pin);
            }
            Event::Device(i, status)
                if self.phase == Phase::Starting
                    && self.source == Source::Usb
                    && i as usize == self.devices.len() =>
            {
                self.devices.push(status)
            }
            Event::Listed if self.phase == Phase::Starting && self.source == Source::Usb => {
                self.stage(Phase::List)
            }
            Event::Authorized if matches!(self.phase, Phase::Pending | Phase::Connecting) => {
                self.pin = None;
                self.session.approve(Instant::now());
                if !self.id.is_some_and(|i| self.session.accepts_media(i)) {
                    self.stop(Phase::Failed(12));
                    return;
                }
                self.stage(Phase::Connecting);
                self.volume();
            }
            Event::Frame(data) if self.id.is_some_and(|i| self.session.accepts_media(i)) => {
                if self.phase != Phase::Live {
                    self.stage(Phase::Live);
                    self.measured = Instant::now();
                }
                self.frames += 1;
                self.revision += 1;
                self.picture = Some(data);
            }
            Event::Error(e) => self.stop(Phase::Failed(e)),
            Event::End => self.stop(Phase::Ended),
            _ => self.stop(Phase::Failed(9)),
        }
    }
    pub fn pin_prompt(&self) -> Option<(String, u64)> {
        if self.phase != Phase::Pending || self.source != Source::AirPlay {
            return None;
        }
        let remaining = TIMEOUT
            .as_secs()
            .checked_sub(self.since.elapsed().as_secs())?;
        (remaining > 0).then_some((format!("{:04}", self.pin?), remaining))
    }

    pub fn poll(&mut self) -> bool {
        let now = Instant::now();
        if !self.active() {
            return false;
        }
        if self.phase == Phase::Stopping {
            if let Some(ok) = self.rx.as_mut().and_then(Receiver::finished) {
                self.rx = None;
                self.stage(if !ok && !matches!(self.after_stop, Phase::Failed(_)) {
                    Phase::Failed(5)
                } else {
                    self.after_stop
                });
                return true;
            }
            return false;
        }
        if now.duration_since(self.last_tick) > Duration::from_secs(10) {
            self.stop(Phase::Ended);
            return true;
        }
        let tick = self.pin.is_some()
            && self
                .last_tick
                .saturating_duration_since(self.since)
                .as_secs()
                != now.duration_since(self.since).as_secs();
        self.last_tick = now;
        let deadline = if self.phase == Phase::Starting && self.source == Source::AirPlay {
            // GStreamer scans its plugin registry on a clean installation, before advertising.
            Duration::from_secs(90)
        } else {
            TIMEOUT
        };
        if matches!(
            self.phase,
            Phase::Pending | Phase::Starting | Phase::Connecting
        ) && self.since.elapsed() >= deadline
        {
            self.stop(Phase::Failed(12));
            return true;
        }
        let mut changed = tick;
        if let Some(rx) = &self.rx {
            let (events, dropped) = rx.drain();
            self.dropped = dropped;
            for e in events {
                self.event(e);
                changed = true;
                if self.phase == Phase::Stopping {
                    break;
                }
            }
        }
        if self.phase == Phase::Live
            && self.source != Source::Test
            && self.measured.elapsed() >= Duration::from_secs(1)
        {
            self.fps = Some(
                (self.frames - self.start_count) as f32 / self.measured.elapsed().as_secs_f32(),
            );
            self.start_count = self.frames;
            self.measured = Instant::now();
            changed = true;
        }
        changed
    }
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        if self.source == Source::Test {
            return Some(self.session.dimensions());
        }
        self.picture.as_ref().map(|f| {
            if self.turns % 2 == 1 {
                (f.height(), f.width())
            } else {
                f.dimensions()
            }
        })
    }
    pub fn diagnostics(&self) -> String {
        format!(
            "source={} state={:?} dimensions={:?} fps={} skipped={} latency_ms=N/A audio={}\n",
            self.source.label(),
            self.phase,
            self.dimensions(),
            self.fps.map_or("N/A".into(), |v| format!("{v:.1}")),
            self.dropped,
            if self.source == Source::Test {
                "none"
            } else {
                "default (requested)"
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_retry_preserves_deadline_and_leading_zeroes() {
        let mut c = Controller::new(Settings::default());
        c.select(Source::AirPlay);
        c.stage(Phase::Listening);
        c.event(Event::Pin(7));
        assert_eq!(c.pin_prompt(), Some(("0007".into(), 30)));
        c.since = Instant::now() - Duration::from_secs(4);
        c.last_tick = c.since + Duration::from_secs(3);
        c.event(Event::Pin(42));
        assert!(c.poll());
        assert_eq!(c.pin_prompt(), Some(("0042".into(), 26)));
        c.event(Event::Authorized);
        assert_eq!(c.pin_prompt(), None);
        c.stop(Phase::Idle);
        assert_eq!(c.pin_prompt(), None);
    }

    #[test]
    fn approval_and_disconnect() {
        let mut c = Controller::new(Settings::default());
        c.select(Source::AirPlay);
        c.stage(Phase::Listening);
        c.event(Event::Pin(8765));
        assert!(!c.diagnostics().contains("8765"));
        c.event(Event::Frame(image::RgbaImage::new(1, 1)));
        assert!(c.picture.is_none());
        assert_eq!(c.phase, Phase::Failed(9));
        for _ in 0..100 {
            c.stage(Phase::Listening);
            c.event(Event::Pin(4321));
            c.event(Event::Authorized);
            c.event(Event::Frame(image::RgbaImage::new(1, 2)));
            assert!(c.pin.is_none());
            assert_eq!(c.dimensions(), Some((1, 2)));
            c.event(Event::End);
            assert!(c.picture.is_none());
        }
    }
    #[test]
    fn timeout_rejection_and_suspend_clear_media() {
        let mut c = Controller::new(Settings::default());
        c.start(false);
        c.since = Instant::now() - TIMEOUT;
        assert!(c.poll());
        assert_eq!(c.phase, Phase::Failed(12));
        c.start(false);
        c.stop(Phase::Idle);
        assert_eq!(c.session.state(), State::Idle);
        c.start(false);
        c.enter();
        c.last_tick = Instant::now() - Duration::from_secs(15);
        assert!(c.poll());
        assert_eq!(c.phase, Phase::Ended);
        assert!(c.session.frame(Instant::now()).is_none());
    }

    #[test]
    fn usb_requires_ready_and_choice() {
        let mut c = Controller::new(Settings::default());
        c.select(Source::Usb);
        c.stage(Phase::Starting);
        c.event(Event::Device(0, 1));
        c.event(Event::Device(1, 3));
        c.event(Event::Listed);
        c.enter();
        assert!(c.id.is_none());
        c.selected = 1;
        c.enter();
        assert_eq!(c.phase, Phase::Connecting);
        c.event(Event::Authorized);
        c.event(Event::Error(4));
        assert_eq!(c.phase, Phase::Failed(4));
    }
}
