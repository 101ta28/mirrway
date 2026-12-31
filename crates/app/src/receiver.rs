use std::{
    collections::VecDeque,
    env,
    io::{self, Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    AirPlay,
    Usb,
    Test,
}
impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::AirPlay => "AirPlay",
            Self::Usb => "USB",
            Self::Test => "Test",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Readiness {
    NeedsTrust,
    NeedsUnlock,
    MissingDriver,
    Candidate,
    Blocked,
    UnknownFilter,
    Unsupported,
    UnknownDevice,
}

#[derive(Clone, Copy, Debug)]
pub struct Device {
    pub family: &'static str,
    pub readiness: Readiness,
}

impl Device {
    fn decode(value: u32) -> io::Result<Self> {
        let family = match value >> 8 {
            0 => "USB",
            1 => "iPhone",
            2 => "iPad",
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        let readiness = match value & 255 {
            0 => Readiness::NeedsTrust,
            1 => Readiness::NeedsUnlock,
            2 => Readiness::MissingDriver,
            // Legacy helpers reported readiness without identifying an iOS
            // device or re-checking selection after a cable change.
            3 if value >> 8 == 0 => Readiness::UnknownDevice,
            3 => Readiness::Candidate,
            4 => Readiness::Blocked,
            5 => Readiness::UnknownFilter,
            6 => Readiness::Unsupported,
            7 => Readiness::UnknownDevice,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        Ok(Self { family, readiness })
    }
}

/// Stable, anonymous reasons for the UI and exported diagnostics. Never carry
/// native log text (which may contain a device identifier or a PIN).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    UsbScan,
    UsbTrust,
    UsbDriver,
    UsbCapture,
    Shutdown,
    Discovery,
    Video,
    Protocol,
    MissingReceiver,
    Disabled,
    ApprovalExpired,
    NoVideo,
    UsbDisconnected,
    Busy,
    UsbNotReady,
    Start,
    StartTimeout,
    UsbRestore,
}
impl Failure {
    fn from_wire(value: u32) -> io::Result<Self> {
        Ok(match value {
            1 => Self::UsbScan,
            2 => Self::UsbTrust,
            3 => Self::UsbDriver,
            4 => Self::UsbCapture,
            // Older USB helpers sent reason 5 when im_session_stop failed.
            5 => Self::UsbRestore,
            7 => Self::Discovery,
            8 => Self::Video,
            12 => Self::ApprovalExpired,
            13 => Self::NoVideo,
            14 => Self::UsbDisconnected,
            15 => Self::Busy,
            16 => Self::UsbNotReady,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioStatus {
    OutputError,
    Received,
    OutputStarted,
}

pub enum Event {
    Ready,
    Pin(u32),
    Device(u32, Device),
    Listed,
    Error(Failure),
    End,
    Authorized,
    Frame(image::RgbaImage, Instant),
    Audio(AudioStatus),
}

fn read_event(input: &mut impl Read) -> io::Result<Event> {
    let mut header = [0u8; 12];
    input.read_exact(&mut header)?;
    let mut words = header
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes);
    let (kind, a, b) = (
        words.next().unwrap(),
        words.next().unwrap(),
        words.next().unwrap(),
    );
    Ok(match kind {
        1 if a == 0 && b == 0 => Event::Ready,
        2 if a <= 9999 && b == 0 => Event::Pin(a),
        3 if (1..=4096).contains(&a) && (1..=4096).contains(&b) && a * b <= 4096 * 2160 => {
            let mut frame = image::RgbaImage::new(a, b);
            input.read_exact(&mut frame)?;
            Event::Frame(frame, Instant::now())
        }
        4 if a < 16 => Event::Device(a, Device::decode(b)?),
        5 if a == 0 && b == 0 => Event::Listed,
        6 if b == 0 => Event::Error(Failure::from_wire(a)?),
        7 if a == 0 && b == 0 => Event::End,
        8 if a == 0 && b == 0 => Event::Authorized,
        9 if a == 0 && b == 0 => Event::Audio(AudioStatus::OutputError),
        9 if a == 1 && b == 0 => Event::Audio(AudioStatus::Received),
        9 if a == 2 && b == 0 => Event::Audio(AudioStatus::OutputStarted),
        _ => return Err(io::ErrorKind::InvalidData.into()),
    })
}

#[derive(Default)]
struct Inbox {
    events: VecDeque<Event>,
    dropped: u64,
    intervals: crate::media::FrameIntervals,
}
impl Inbox {
    fn push(&mut self, event: Event) -> bool {
        // Measure every completed pipe read, including frames replaced in this queue.
        if let Event::Frame(_, time) = &event {
            self.intervals.record(*time);
        }
        if matches!(event, Event::Frame(..))
            && let Some(i) = self
                .events
                .iter()
                .position(|e| matches!(e, Event::Frame(..)))
        {
            // Never let alternating pictures and audio updates retain a queue of 4K images.
            // A pre-approval frame must not be hidden by a later authorization event.
            if !self
                .events
                .iter()
                .skip(i + 1)
                .all(|e| matches!(e, Event::Audio(_)))
            {
                self.events.clear();
                self.events.push_back(Event::Error(Failure::Protocol));
                return false;
            }
            self.events.remove(i);
            self.dropped += 1;
        }
        if self.events.len() >= 32 {
            self.events.clear();
            self.events.push_back(Event::Error(Failure::Protocol));
            return false;
        }
        self.events.push_back(event);
        true
    }
}

struct Job(HANDLE);
impl Job {
    fn attach(child: &Child) -> io::Result<Self> {
        // SAFETY: the job handle is owned here, and the child remains live during assignment.
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Self(h);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Input {
    Device,
    Fixture,
    Soak,
}

#[derive(Debug, PartialEq)]
pub enum Shutdown {
    Clean,
    Abnormal,
    UsbFailure,
    RestoreUnconfirmed,
}

pub struct Receiver {
    child: Child,
    input: Option<SyncSender<u8>>,
    inbox: Arc<Mutex<Inbox>>,
    pub updates: async_channel::Receiver<()>,
    _job: Job,
    stopping: Option<Instant>,
    usb_selected: bool,
}
fn target() -> io::Result<PathBuf> {
    let exe = env::current_exe()?;
    let dir = exe.parent().ok_or(io::ErrorKind::NotFound)?;
    // A development package may be placed alongside a separately built runtime.
    if dir.join("runtime").is_dir() {
        return Ok(dir.join("runtime"));
    }
    if matches!(
        dir.file_name().and_then(|s| s.to_str()),
        Some("debug" | "release")
    ) {
        return Ok(dir.parent().ok_or(io::ErrorKind::NotFound)?.into());
    }
    Err(io::ErrorKind::NotFound.into())
}

impl Receiver {
    fn command(root: &Path, source: Source) -> io::Result<Command> {
        let air = source == Source::AirPlay;
        let mut cmd = Command::new(root.join(if air {
            "receiver-build/uxplay.exe"
        } else {
            "usb-build/mirrway-usb.exe"
        }));
        cmd.current_dir(root)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if air {
            let ucrt = root.join("msys64/ucrt64");
            let system = PathBuf::from(env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?)
                .join("System32");
            cmd.env(
                "PATH",
                env::join_paths([ucrt.join("bin"), system]).map_err(io::Error::other)?,
            )
            .env("GST_PLUGIN_SYSTEM_PATH_1_0", ucrt.join("lib/gstreamer-1.0"))
            .env("GST_REGISTRY", root.join("receiver-build/registry.bin"))
            .env_remove("GST_PLUGIN_PATH")
            .env_remove("GST_PLUGIN_PATH_1_0")
            .env_remove("GST_DEBUG_FILE")
            .env_remove("GST_DEBUG_DUMP_DOT_DIR");
        }
        Ok(cmd)
    }

    pub fn start(source: Source, name: &str, input_mode: Input) -> io::Result<Self> {
        Self::start_in(&target()?, source, name, input_mode)
    }

    fn start_in(root: &Path, source: Source, name: &str, input_mode: Input) -> io::Result<Self> {
        let mut cmd = Self::command(root, source)?;
        let air = source == Source::AirPlay;
        if input_mode != Input::Device {
            cmd.arg(if input_mode == Input::Soak {
                "--soak"
            } else {
                "--fixture"
            });
        } else if air {
            if !crate::settings::valid_name(name) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            cmd.arg("--airplay");
        } else {
            cmd.arg("--usb");
        }
        let mut child = cmd.spawn()?;
        let job = Job::attach(&child).inspect_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
        })?;
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let tx = inbox.clone();
        // Coalesce wakeups as well as frames. Never block either pipe on the UI.
        let (signal, updates) = async_channel::bounded(1);
        let ready = signal.clone();
        thread::Builder::new()
            .name("mirrway-media".into())
            .spawn(move || {
                loop {
                    let event = read_event(&mut output).unwrap_or(Event::Error(Failure::Protocol));
                    let end = matches!(event, Event::Error(_) | Event::End);
                    let ok = tx.lock().unwrap().push(event);
                    let _ = ready.try_send(());
                    if !ok || end {
                        break;
                    }
                }
            })?;
        // Once startup bytes have been sent, never wait on a child pipe on
        // the UI thread. A stalled receiver must still be possible to stop.
        if input_mode == Input::Device {
            input.write_all(&[101])?;
            if air {
                input.write_all(&[name.len() as u8])?;
                input.write_all(name.as_bytes())?;
            }
        }
        let (commands, queue) = mpsc::sync_channel(32);
        let errors = inbox.clone();
        thread::Builder::new()
            .name("mirrway-control".into())
            .spawn(move || {
                for byte in queue {
                    if input.write_all(&[byte]).is_err() {
                        errors.lock().unwrap().push(Event::Error(Failure::Protocol));
                        let _ = signal.try_send(());
                        return;
                    }
                }
                // Both children also treat a closed command pipe as stop.
                let _ = input.write_all(&[255]);
            })?;
        Ok(Self {
            child,
            input: Some(commands),
            inbox,
            updates,
            _job: job,
            stopping: None,
            usb_selected: false,
        })
    }
    pub fn send(&mut self, byte: u8) -> io::Result<()> {
        // Only device selection (128..143) can start a USB capture.
        if (128..144).contains(&byte) {
            self.usb_selected = true;
        }
        self.input
            .as_ref()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .try_send(byte)
            .map_err(io::Error::other)
    }
    pub fn drain(&self) -> (VecDeque<Event>, u64, Option<Duration>) {
        let mut inbox = self.inbox.lock().unwrap();
        (
            std::mem::take(&mut inbox.events),
            inbox.dropped,
            inbox.intervals.longest.get(),
        )
    }
    pub fn stop(&mut self) {
        if self.stopping.is_none() {
            self.stopping = Some(Instant::now());
            self.input.take();
        }
    }
    pub fn finished(&mut self) -> Option<Shutdown> {
        if let Ok(Some(status)) = self.child.try_wait() {
            return Some(if status.success() {
                Shutdown::Clean
            } else if self.usb_selected {
                // Exit 1 can be a reported capture error OR external termination.
                // Only trust the former when a matching error event was received.
                if status.code() == Some(1) {
                    Shutdown::UsbFailure
                } else {
                    Shutdown::RestoreUnconfirmed
                }
            } else {
                Shutdown::Abnormal
            });
        }
        // Mirract may wait for I/O, a restore lease and two 12 s observation
        // windows before Windows re-enumerates the normal USB interfaces.
        let grace = Duration::from_secs(if self.usb_selected { 60 } else { 8 });
        if self.stopping.is_some_and(|time| time.elapsed() > grace) {
            let _ = self.child.kill();
            return Some(if self.usb_selected {
                Shutdown::RestoreUnconfirmed
            } else {
                Shutdown::Abnormal
            });
        }
        None
    }

    #[cfg(test)]
    pub fn fixture_for_test(source: Source) -> Self {
        let root = fixture_root();
        Self::start_in(&root, source, "", Input::Fixture).unwrap()
    }
    #[cfg(test)]
    pub fn simulate_crash(&mut self) {
        self.child.kill().unwrap();
    }
    pub fn child_process(&self) -> &Child {
        &self.child
    }
}
impl Drop for Receiver {
    fn drop(&mut self) {
        self.stop();
        while self.finished().is_none() {
            thread::sleep(Duration::from_millis(25));
        }
    }
}

// Use the same (non-verbatim) path as the app so GStreamer can reuse
// the same plugin cache between the release binary and integration tests.
#[cfg(test)]
fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("target")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the local AirPlay helper and UCRT64 DLLs"]
    fn native_name_pipe_validates_utf8_and_limits_without_advertising() {
        let root = fixture_root();
        let test = |name: &[u8], expected: i32| {
            let mut child = Receiver::command(&root, Source::AirPlay)
                .unwrap()
                .arg("--check-name")
                .spawn()
                .unwrap();
            let mut bytes = vec![name.len() as u8];
            bytes.extend_from_slice(name);
            child.stdin.take().unwrap().write_all(&bytes).unwrap();
            let output = child.wait_with_output().unwrap();
            assert_eq!(output.status.code(), Some(expected));
            assert!(output.stdout.is_empty());
        };
        test("会議室 1_A-2".as_bytes(), 0);
        test("ミラーリング".as_bytes(), 0);
        test("X".repeat(32).as_bytes(), 0);
        test("X".repeat(33).as_bytes(), 2);
        test("室".repeat(16).as_bytes(), 0);
        test("室".repeat(17).as_bytes(), 2);
        for invalid in [
            &[0xc3, 0x28][..],
            b"-invalid",
            b"bad.label",
            b"bad@name",
            "会議室　1".as_bytes(),
            "test\u{200b}1".as_bytes(),
            "Room 🎵".as_bytes(),
            b"bad\0name",
            b"trailing ",
            b"",
        ] {
            test(invalid, 2);
        }
    }

    #[test]
    #[ignore = "requires the local AirPlay helper and UCRT64 DLLs"]
    fn early_audio_failure_is_reported_only_after_authorization() {
        let output = Receiver::command(&fixture_root(), Source::AirPlay)
            .unwrap()
            .arg("--check-audio-error")
            .output()
            .unwrap();
        assert!(output.status.success());
        let mut events = &output.stdout[..];
        assert!(matches!(read_event(&mut events), Ok(Event::Pin(37))));
        assert!(matches!(read_event(&mut events), Ok(Event::Authorized)));
        assert!(matches!(
            read_event(&mut events),
            Ok(Event::Audio(AudioStatus::OutputError))
        ));
        assert!(
            events.is_empty(),
            "a late enqueue must not clear the failure"
        );
    }

    #[test]
    #[ignore = "requires the local USB helper"]
    fn usb_reports_endpoint_failure_and_only_releases_it_on_playback_start() {
        let output = Receiver::command(&fixture_root(), Source::Usb)
            .unwrap()
            .arg("--check-audio-status")
            .output()
            .unwrap();
        assert!(output.status.success());
        let mut events = &output.stdout[..];
        for expected in [
            AudioStatus::Received,
            AudioStatus::OutputError,
            AudioStatus::OutputStarted,
        ] {
            assert!(matches!(read_event(&mut events), Ok(Event::Audio(a)) if a == expected));
        }
        assert!(
            events.is_empty(),
            "unexpected USB audio data or duplicate status"
        );
    }

    #[test]
    #[ignore = "requires the local USB helper"]
    fn usb_cancel_during_selection_prevents_authorization() {
        let mut child = Receiver::command(&fixture_root(), Source::Usb)
            .unwrap()
            .arg("--fixture")
            .spawn()
            .unwrap();
        // Enqueue selection, a volume change, and cancellation in a single write.
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&[128, 42, 255])
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let mut events = &output.stdout[..];
        assert!(matches!(read_event(&mut events), Ok(Event::Device(0, _))));
        assert!(matches!(
            read_event(&mut events),
            Ok(Event::Device(
                1,
                Device {
                    family: "iPad",
                    readiness: Readiness::NeedsTrust
                }
            ))
        ));
        assert!(matches!(
            read_event(&mut events),
            Ok(Event::Device(
                2,
                Device {
                    family: "USB",
                    readiness: Readiness::UnknownDevice
                }
            ))
        ));
        assert!(matches!(read_event(&mut events), Ok(Event::Listed)));
        assert!(events.is_empty(), "cancelled selection started capture");
    }

    #[test]
    fn rejects_invalid_frames_before_allocation() {
        for (a, b) in [(0, 1), (1, u32::MAX), (4096, 4096), (4000, 0)] {
            let header = [3u32, a, b].map(u32::to_le_bytes).concat();
            assert_eq!(
                read_event(&mut header.as_slice()).err().unwrap().kind(),
                io::ErrorKind::InvalidData
            );
        }
        let bytes = [3u32, 2, 2].map(u32::to_le_bytes).concat();
        assert_eq!(
            read_event(&mut bytes.as_slice()).err().unwrap().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
    #[test]
    fn mailbox_keeps_latest_picture_and_control_order() {
        let mut inbox = Inbox::default();
        inbox.push(Event::Authorized);
        let now = Instant::now();
        assert_eq!(inbox.intervals.longest.get(), None);
        for n in 1..101 {
            let time = now + Duration::from_millis(33 * u64::from(n));
            inbox.push(Event::Frame(image::RgbaImage::new(n, 1), time));
        }
        assert_eq!(inbox.dropped, 99);
        assert_eq!(
            inbox.intervals.longest.get(),
            Some(Duration::from_millis(33))
        );
        assert!(matches!(inbox.events.pop_front(), Some(Event::Authorized)));
        assert!(matches!(inbox.events.pop_front(),Some(Event::Frame(f, _)) if f.width()==100));
        for _ in 0..32 {
            assert!(inbox.push(Event::Ready));
        }
        assert!(!inbox.push(Event::Ready));
    }

    #[test]
    fn alternating_audio_and_video_keep_only_one_image() {
        let mut inbox = Inbox::default();
        let frame = || Event::Frame(image::RgbaImage::new(2, 2), Instant::now());
        for i in 0..16 {
            let state = if i % 2 == 0 {
                AudioStatus::Received
            } else {
                AudioStatus::OutputError
            };
            assert!(inbox.push(Event::Audio(state)));
            assert!(inbox.push(frame()));
        }
        assert_eq!(inbox.dropped, 15);
        assert_eq!(inbox.events.len(), 17);
        assert!(inbox.push(Event::Authorized));
        assert!(!inbox.push(frame()));
        assert!(matches!(
            inbox.events.pop_front(),
            Some(Event::Error(Failure::Protocol))
        ));
    }

    #[test]
    fn only_allow_known_usb_families_and_readiness_codes() {
        assert_eq!(
            Device::decode(3).unwrap().readiness,
            Readiness::UnknownDevice
        );
        assert_eq!(
            Device::decode(0x103).unwrap().readiness,
            Readiness::Candidate
        );
        assert_eq!(
            Device::decode(0x203).unwrap().readiness,
            Readiness::Candidate
        );
        assert_eq!(Device::decode(0x200).unwrap().family, "iPad");
        for value in [8, 0x108, 0x303, u32::MAX] {
            assert!(Device::decode(value).is_err());
        }
    }

    #[test]
    fn legacy_usb_restore_failure_keeps_its_recovery_guidance() {
        let bytes = [6u32, 5, 0].map(u32::to_le_bytes).concat();
        assert!(matches!(
            read_event(&mut bytes.as_slice()),
            Ok(Event::Error(Failure::UsbRestore))
        ));
    }

    #[test]
    fn control_headers_reject_unknown_or_reserved_data() {
        for header in [
            [0u32, 0, 0],
            [1, 1, 0],
            [2, 10000, 0],
            [5, 0, 42],
            [6, 65535, 0],
            [6, 6, 0],
            [6, 32, 0],
            [7, 0, 1],
            [8, 0, 1],
            [9, 2, 1],
            [9, 3, 0],
        ] {
            let data = header.map(u32::to_le_bytes).concat();
            assert_eq!(
                read_event(&mut data.as_slice()).err().unwrap().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
}
