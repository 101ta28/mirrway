use crate::{
    media::{Metrics, Picture},
    receiver::{AudioStatus, Device, Event, Failure, Input, Readiness, Receiver, Shutdown, Source},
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
    Failed(Failure),
    Ended,
}

pub struct Controller {
    pub source: Source,
    pub phase: Phase,
    pub session: Session,
    pub devices: Vec<Device>,
    pub selected: usize,
    pub pin: Option<u32>,
    pub picture: Option<Picture>,
    pub revision: u64,
    pub turns: u8,
    pub metrics: Metrics,
    pub audio_status: Option<AudioStatus>,
    pub settings: Settings,
    rx: Option<Receiver>,
    id: Option<u64>,
    after_stop: Phase,
    since: Instant,
    last_tick: Instant,
    power_generation: u64,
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
            metrics: Metrics::default(),
            audio_status: None,
            settings,
            rx: None,
            id: None,
            after_stop: Phase::Idle,
            since: now,
            last_tick: now,
            power_generation: crate::power::generation(),
        }
    }
    pub fn active(&self) -> bool {
        !matches!(self.phase, Phase::Idle | Phase::Failed(_) | Phase::Ended)
    }
    pub fn updates(&self) -> Option<async_channel::Receiver<()>> {
        self.rx
            .as_ref()
            .filter(|_| self.phase != Phase::Stopping)
            .map(|r| r.updates.clone())
    }
    pub fn select(&mut self, s: Source) {
        if !self.active() {
            self.source = s;
            self.phase = Phase::Idle;
            self.turns = 0;
            self.metrics = Metrics::default();
            self.audio_status = None;
        }
    }
    fn stage(&mut self, phase: Phase) {
        self.phase = phase;
        self.since = Instant::now();
    }
    pub fn start(&mut self, input: Input) {
        if self.active() {
            return;
        }
        self.metrics = Metrics::default();
        self.audio_status = None;
        self.last_tick = Instant::now();
        self.power_generation = crate::power::generation();
        if self.source == Source::Test {
            self.id = self.session.request(Instant::now());
            self.stage(Phase::Pending);
        } else if self.settings.enabled {
            match Receiver::start(self.source, &self.settings.name, input) {
                Ok(rx) => {
                    self.rx = Some(rx);
                    self.stage(Phase::Starting);
                }
                Err(e) => self.stage(Phase::Failed(if e.kind() == std::io::ErrorKind::NotFound {
                    Failure::MissingReceiver
                } else {
                    Failure::Start
                })),
            }
        } else {
            self.stage(Phase::Failed(Failure::Disabled))
        }
    }
    pub fn rescan(&mut self) {
        if self.phase == Phase::List && self.source == Source::Usb {
            self.devices.clear();
            self.selected = 0;
            self.stage(Phase::Starting);
            self.send(102);
        }
    }
    pub fn can_connect(&self) -> bool {
        self.phase == Phase::List
            && self
                .devices
                .get(self.selected)
                .is_some_and(|device| device.readiness == Readiness::Candidate)
    }
    pub fn enter(&mut self) {
        if self.phase == Phase::List {
            if !self.can_connect() {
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
                self.stop(Phase::Failed(Failure::ApprovalExpired));
            }
        } else if !self.active() {
            self.start(Input::Device)
        }
    }
    fn send(&mut self, command: u8) {
        if self.phase != Phase::Stopping
            && self.rx.as_mut().is_some_and(|r| r.send(command).is_err())
        {
            self.stop(Phase::Failed(Failure::Protocol));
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
        self.metrics.stop();
        self.audio_status = None;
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
            Event::Authorized
                if matches!(self.session.state(), State::Pending(_))
                    && matches!(
                        (self.source, self.phase),
                        (Source::AirPlay, Phase::Pending) | (Source::Usb, Phase::Connecting)
                    ) =>
            {
                self.pin = None;
                self.session.approve(Instant::now());
                if !self.id.is_some_and(|i| self.session.accepts_media(i)) {
                    self.stop(Phase::Failed(Failure::ApprovalExpired));
                    return;
                }
                self.stage(Phase::Connecting);
                self.volume();
            }
            Event::Audio(status)
                if self.id.is_some_and(|i| self.session.accepts_media(i))
                    && (status != AudioStatus::OutputStarted || self.source == Source::Usb) =>
            {
                // Packet arrival alone cannot prove a failed output device recovered.
                if status != AudioStatus::Received || self.audio_status.is_none() {
                    self.audio_status = Some(status);
                }
            }
            Event::Frame(data, received)
                if self.id.is_some_and(|i| self.session.accepts_media(i)) =>
            {
                if self.phase != Phase::Live {
                    self.stage(Phase::Live);
                }
                self.metrics.received(received);
                self.revision += 1;
                self.picture = Some(Picture::new(data, received));
            }
            Event::Error(Failure::Protocol) if self.phase == Phase::Starting => {
                self.stop(Phase::Failed(Failure::Start));
            }
            Event::Error(e) => self.stop(Phase::Failed(e)),
            Event::End => self.stop(Phase::Ended),
            _ => self.stop(Phase::Failed(Failure::Protocol)),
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

    /// Returns whether the controls changed. A new frame of the same size
    /// updates only the preview via `revision` between FPS samples.
    pub fn poll(&mut self) -> bool {
        let now = Instant::now();
        if !self.active() {
            return false;
        }
        if self.phase == Phase::Stopping {
            if let Some(outcome) = self.rx.as_mut().and_then(Receiver::finished) {
                self.rx = None;
                self.stage(match (outcome, self.after_stop) {
                    (Shutdown::RestoreUnconfirmed, _)
                    | (Shutdown::UsbFailure, Phase::Failed(Failure::Protocol)) => {
                        Phase::Failed(Failure::UsbRestore)
                    }
                    (Shutdown::Clean, reason) | (_, reason @ Phase::Failed(_)) => reason,
                    (Shutdown::UsbFailure, _) => Phase::Failed(Failure::UsbRestore),
                    _ => Phase::Failed(Failure::Shutdown),
                });
                return true;
            }
            return false;
        }
        if self.power_generation != crate::power::generation()
            || now.duration_since(self.last_tick) > Duration::from_secs(10)
        {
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
            self.stop(Phase::Failed(match self.phase {
                Phase::Starting => Failure::StartTimeout,
                Phase::Connecting if matches!(self.session.state(), State::Streaming(_)) => {
                    Failure::NoVideo
                }
                Phase::Connecting => Failure::UsbNotReady,
                _ => Failure::ApprovalExpired,
            }));
            return true;
        }
        let before = (self.dimensions(), self.audio_status);
        let mut changed = tick;
        if let Some(rx) = &self.rx {
            let (events, dropped, max_gap) = rx.drain();
            self.metrics.max_ipc_gap = max_gap;
            self.metrics.skipped = dropped;
            for e in events {
                self.event(e);
                changed = true;
                if self.phase == Phase::Stopping {
                    break;
                }
            }
        }
        if self.phase == Phase::Live {
            return self.metrics.sample(Instant::now())
                || before != (self.dimensions(), self.audio_status);
        }
        changed
    }
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        if self.phase != Phase::Live {
            return None;
        }
        if self.source == Source::Test {
            return Some(self.session.dimensions());
        }
        self.picture.as_ref().map(|f| f.dimensions(self.turns))
    }
    pub fn child_process(&self) -> Option<&std::process::Child> {
        self.rx.as_ref().map(Receiver::child_process)
    }

    pub fn diagnostics(&self) -> String {
        let m = &self.metrics;
        let number = |v: Option<f32>| v.map_or_else(|| "N/A".to_string(), |v| format!("{v:.1}"));
        let millis =
            |duration: Option<Duration>| number(duration.map(|d| d.as_secs_f32() * 1000.0));
        let dimensions = self
            .dimensions()
            .map_or_else(|| "N/A".to_string(), |(x, y)| format!("{x}x{y}"));
        let audio = match (self.source, self.phase, self.audio_status) {
            (Source::Test, _, _) => "synthetic_silent",
            (_, Phase::Live | Phase::Connecting, Some(AudioStatus::Received)) => "packets_received",
            (_, Phase::Live | Phase::Connecting, Some(AudioStatus::OutputStarted)) => {
                "output_started"
            }
            (_, Phase::Live | Phase::Connecting, Some(AudioStatus::OutputError)) => "output_error",
            (_, Phase::Live | Phase::Connecting, None) => "not_observed",
            _ => "inactive",
        };
        let usb = if self.source == Source::Usb && self.phase == Phase::List {
            self.devices.get(self.selected).map_or_else(
                || "not_detected".to_string(),
                |d| format!("{:?}", d.readiness),
            )
        } else {
            "N/A".into()
        };
        format!(
            concat!(
                "mirrway={} source={} state={:?} dimensions={}\n",
                "ipc_fps={} preview_fps={} ipc_frames={} preview_frames={} queue_skipped={} preview_skipped={}\n",
                "max_ipc_gap_ms={} max_preview_gap_ms={} last_ipc_to_preview_ms={}\n",
                "glass_to_glass_ms=N/A av_offset_ms=N/A\n",
                "audio={} output={} volume={} muted={} usb_readiness={}\n"
            ),
            env!("CARGO_PKG_VERSION"),
            self.source.label(),
            self.phase,
            dimensions,
            number(m.received_fps),
            number(m.preview_fps),
            m.frames + m.skipped,
            m.submitted.get(),
            m.skipped,
            m.preview_skipped,
            millis(m.max_ipc_gap),
            millis(m.preview_intervals.longest.get()),
            millis(m.last_wait.get()),
            audio,
            if self.source != Source::Test && matches!(self.phase, Phase::Live | Phase::Connecting)
            {
                "windows_default_requested"
            } else {
                "none"
            },
            self.settings.volume,
            self.settings.mute,
            usb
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
        c.event(Event::Frame(image::RgbaImage::new(1, 1), Instant::now()));
        assert!(c.picture.is_none());
        assert_eq!(c.phase, Phase::Failed(Failure::Protocol));
        for _ in 0..100 {
            c.stage(Phase::Listening);
            c.event(Event::Pin(4321));
            c.event(Event::Authorized);
            c.event(Event::Frame(image::RgbaImage::new(1, 2), Instant::now()));
            assert!(c.pin.is_none());
            assert_eq!(c.dimensions(), Some((1, 2)));
            c.event(Event::End);
            assert!(c.picture.is_none());
        }
    }
    fn pending_receiver() -> Controller {
        let mut c = Controller::new(Settings {
            name: "Private会議室".into(),
            ..Settings::default()
        });
        c.select(Source::AirPlay);
        c.stage(Phase::Listening);
        c.event(Event::Pin(6729));
        c
    }

    #[test]
    fn media_requires_a_single_valid_approval() {
        for event in [
            Event::Audio(AudioStatus::Received),
            Event::Audio(AudioStatus::OutputError),
            Event::Audio(AudioStatus::OutputStarted),
            Event::Frame(image::RgbaImage::new(2, 2), Instant::now()),
        ] {
            let mut c = pending_receiver();
            c.event(event);
            assert_eq!(c.phase, Phase::Failed(Failure::Protocol));
            assert!(c.pin.is_none() && c.picture.is_none() && c.audio_status.is_none());
        }
        let mut c = pending_receiver();
        c.event(Event::Authorized);
        c.event(Event::Authorized);
        assert_eq!(c.phase, Phase::Failed(Failure::Protocol));
        assert_eq!(c.session.state(), State::Idle);
    }

    #[test]
    fn usb_playback_restart_clears_the_error_without_interrupting_video() {
        let mut c = Controller::new(Settings::default());
        c.select(Source::Usb);
        c.stage(Phase::Starting);
        c.event(Event::Device(
            0,
            Device {
                family: "iPad",
                readiness: Readiness::Candidate,
            },
        ));
        c.event(Event::Listed);
        c.enter();
        c.event(Event::Authorized);
        c.event(Event::Frame(image::RgbaImage::new(4, 2), Instant::now()));
        for (status, expected) in [
            (AudioStatus::Received, "packets_received"),
            (AudioStatus::OutputError, "output_error"),
            (AudioStatus::Received, "output_error"),
            (AudioStatus::OutputStarted, "output_started"),
            (AudioStatus::Received, "output_started"),
        ] {
            c.event(Event::Audio(status));
            assert!(c.diagnostics().contains(&format!("audio={expected} ")));
            assert_eq!(c.phase, Phase::Live);
            assert_eq!(c.dimensions(), Some((4, 2)));
        }
        c.stop(Phase::Idle);
        assert!(c.audio_status.is_none());
    }

    #[test]
    fn timeout_after_acceptance_is_not_an_approval_error() {
        let mut c = pending_receiver();
        c.event(Event::Authorized);
        c.event(Event::Audio(AudioStatus::Received));
        c.since = Instant::now() - TIMEOUT;
        assert!(c.poll());
        assert_eq!(c.phase, Phase::Failed(Failure::NoVideo));
        assert!(c.diagnostics().contains("NoVideo"));
        assert!(c.audio_status.is_none());
        assert_eq!(c.session.state(), State::Idle);
    }

    #[test]
    fn export_excludes_identity_and_stale_measurements() {
        let mut c = pending_receiver();
        let report = c.diagnostics();
        for text in ["6729", "Private", "会議室"] {
            assert!(!report.contains(text));
        }
        assert!(report.contains("dimensions=N/A"));
        c.event(Event::Authorized);
        c.event(Event::Audio(AudioStatus::OutputError));
        c.event(Event::Audio(AudioStatus::Received));
        let now = Instant::now();
        c.event(Event::Frame(image::RgbaImage::new(11, 19), now));
        c.event(Event::Frame(image::RgbaImage::new(12, 20), now));
        c.metrics.submit(c.picture.as_ref().unwrap(), now);
        c.metrics.sample(now + Duration::from_secs(1));
        let report = c.diagnostics();
        for text in [
            "dimensions=12x20",
            "preview_fps=1.0",
            "ipc_fps=2.0",
            "preview_skipped=1",
            "glass_to_glass_ms=N/A",
            "av_offset_ms=N/A",
            "audio=output_error",
        ] {
            assert!(report.contains(text), "{text}");
        }
        c.stop(Phase::Idle);
        let report = c.diagnostics();
        for text in [
            "dimensions=N/A",
            "preview_fps=N/A",
            "ipc_fps=N/A",
            "max_ipc_gap_ms=N/A",
            "max_preview_gap_ms=N/A",
            "last_ipc_to_preview_ms=N/A",
            "audio=inactive",
            "output=none",
        ] {
            assert!(report.contains(text), "{text}");
        }
        assert!(!report.contains("Private"));
    }

    #[test]
    fn disabled_receivers_cannot_start_or_switch_an_active_source() {
        let mut c = Controller::new(Settings::default());
        for source in [Source::Usb, Source::AirPlay] {
            c.select(source);
            c.enter();
            assert_eq!(c.phase, Phase::Failed(Failure::Disabled));
            assert!(!c.active());
            assert!(c.child_process().is_none());
        }
        c.select(Source::Usb);
        c.stage(Phase::Starting);
        c.event(Event::Listed);
        assert!(!c.can_connect());
        c.select(Source::AirPlay);
        assert_eq!(c.source, Source::Usb);
        c.stop(Phase::Idle);
        c.select(Source::AirPlay);
        assert_eq!(c.source, Source::AirPlay);
    }

    #[test]
    fn timeout_rejection_and_suspend_clear_media() {
        let mut c = Controller::new(Settings::default());
        c.start(Input::Device);
        c.since = Instant::now() - TIMEOUT;
        assert!(c.poll());
        assert_eq!(c.phase, Phase::Failed(Failure::ApprovalExpired));
        c.start(Input::Device);
        c.stop(Phase::Idle);
        assert_eq!(c.session.state(), State::Idle);
        c.start(Input::Device);
        c.enter();
        c.last_tick = Instant::now() - Duration::from_secs(15);
        assert!(c.poll());
        assert_eq!(c.phase, Phase::Ended);
        assert!(c.session.frame(Instant::now()).is_none());
    }

    #[test]
    fn power_transition_invalidates_a_live_session_even_without_a_timer_gap() {
        let mut c = Controller::new(Settings::default());
        assert!(c.dimensions().is_none());
        c.start(Input::Device);
        c.enter();
        assert!(c.dimensions().is_some());
        c.power_generation = c.power_generation.wrapping_sub(1);
        assert!(c.poll());
        assert_eq!(c.phase, Phase::Ended);
        assert_eq!(c.session.state(), State::Idle);
        assert!(c.dimensions().is_none());
        c.enter();
        assert_eq!(c.phase, Phase::Pending);
        assert!(c.dimensions().is_none());
    }

    #[test]
    #[ignore = "requires both native helpers; uses only --fixture"]
    fn receiver_crash_clears_video_before_retrying_in_a_fresh_process() {
        fn pump(c: &mut Controller, until: impl Fn(&Controller) -> bool) {
            let start = Instant::now();
            loop {
                c.poll();
                if c.can_connect() {
                    c.enter();
                }
                if until(c) || !c.active() {
                    return;
                }
                assert!(start.elapsed() < Duration::from_secs(95), "{:?}", c.phase);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let mut c = Controller::new(Settings::default());
        for source in [Source::AirPlay, Source::Usb] {
            c.select(source);
            for interrupt in [true, false] {
                c.rx = Some(Receiver::fixture_for_test(source));
                c.stage(Phase::Starting);
                assert!(c.picture.is_none());
                pump(&mut c, |c| c.phase == Phase::Live);
                assert_eq!(c.phase, Phase::Live);
                assert!(c.picture.is_some());
                if interrupt {
                    c.rx.as_mut().unwrap().simulate_crash()
                } else {
                    c.stop(Phase::Idle)
                }
                pump(&mut c, |c| !c.active());
                let expected = match (source, interrupt) {
                    (_, false) => Phase::Idle,
                    (Source::Usb, true) => Phase::Failed(Failure::UsbRestore),
                    _ => Phase::Failed(Failure::Protocol),
                };
                assert_eq!(c.phase, expected);
                assert!(c.child_process().is_none());
                assert!(c.picture.is_none() && c.pin.is_none() && c.audio_status.is_none());
                assert_eq!(c.session.state(), State::Idle);
            }
        }
    }

    #[test]
    fn usb_requires_ready_and_choice() {
        let mut c = Controller::new(Settings::default());
        c.select(Source::Usb);
        c.stage(Phase::Starting);
        let locked = Device {
            family: "iPad",
            readiness: Readiness::NeedsUnlock,
        };
        let ready = Device {
            family: "iPhone",
            readiness: Readiness::Candidate,
        };
        c.event(Event::Device(0, locked));
        c.event(Event::Device(1, ready));
        c.event(Event::Listed);
        c.enter();
        assert!(c.id.is_none());
        c.selected = 1;
        assert!(c.can_connect());
        c.rescan();
        assert!(c.devices.is_empty());
        assert!(!c.can_connect());
        assert_eq!(c.selected, 0);
        c.event(Event::Device(0, ready));
        c.event(Event::Listed);
        c.enter();
        assert_eq!(c.phase, Phase::Connecting);
        c.event(Event::Authorized);
        c.event(Event::Error(Failure::UsbCapture));
        assert_eq!(c.phase, Phase::Failed(Failure::UsbCapture));
    }
}
