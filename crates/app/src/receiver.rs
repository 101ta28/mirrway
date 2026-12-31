use std::{
    collections::VecDeque,
    env,
    io::{self, Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex},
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

pub enum Event {
    Ready,
    Pin(u32),
    Device(u32, u32),
    Listed,
    Error(u32),
    End,
    Authorized,
    Frame(image::RgbaImage),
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
        1 => Event::Ready,
        2 if a <= 9999 => Event::Pin(a),
        3 if (1..=4096).contains(&a) && (1..=4096).contains(&b) && a * b <= 4096 * 2160 => {
            let mut frame = image::RgbaImage::new(a, b);
            input.read_exact(&mut frame)?;
            Event::Frame(frame)
        }
        4 if a < 16 && b <= 3 => Event::Device(a, b),
        5 => Event::Listed,
        6 => Event::Error(a),
        7 => Event::End,
        8 => Event::Authorized,
        _ => return Err(io::ErrorKind::InvalidData.into()),
    })
}

#[derive(Default)]
struct Inbox {
    events: VecDeque<Event>,
    dropped: u64,
}
impl Inbox {
    fn push(&mut self, event: Event) -> bool {
        if matches!(event, Event::Frame(_)) && matches!(self.events.back(), Some(Event::Frame(_))) {
            self.events.pop_back();
            self.dropped += 1;
        }
        if self.events.len() >= 32 {
            self.events.clear();
            self.events.push_back(Event::Error(9));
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

pub struct Receiver {
    child: Child,
    input: ChildStdin,
    inbox: Arc<Mutex<Inbox>>,
    _job: Job,
    stopping: Option<Instant>,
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
    pub fn start(source: Source, name: &str, fixture: bool) -> io::Result<Self> {
        let root = target()?;
        let air = source == Source::AirPlay;
        let mut cmd = Command::new(root.join(if air {
            "receiver-build/uxplay.exe"
        } else {
            "usb-build/mirrway-usb.exe"
        }));
        cmd.current_dir(&root)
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
        if fixture {
            cmd.arg("--fixture");
        } else if air {
            cmd.args(["--airplay", name]);
        } else {
            cmd.arg("--usb");
        }
        let mut child = cmd.spawn()?;
        let job = Job::attach(&child).inspect_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
        })?;
        let input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let tx = inbox.clone();
        thread::Builder::new()
            .name("mirrway-media".into())
            .spawn(move || {
                loop {
                    let event = read_event(&mut output).unwrap_or(Event::Error(9));
                    let end = matches!(event, Event::Error(_) | Event::End);
                    if !tx.lock().unwrap().push(event) || end {
                        break;
                    }
                }
            })?;
        let mut rx = Self {
            child,
            input,
            inbox,
            _job: job,
            stopping: None,
        };
        if !fixture {
            rx.send(101)?;
        }
        Ok(rx)
    }
    pub fn send(&mut self, byte: u8) -> io::Result<()> {
        self.input.write_all(&[byte])
    }
    pub fn drain(&self) -> (VecDeque<Event>, u64) {
        let mut inbox = self.inbox.lock().unwrap();
        (std::mem::take(&mut inbox.events), inbox.dropped)
    }
    pub fn stop(&mut self) {
        if self.stopping.is_none() {
            self.stopping = Some(Instant::now());
            let _ = self.send(255);
        }
    }
    pub fn finished(&mut self) -> Option<bool> {
        if let Ok(Some(status)) = self.child.try_wait() {
            return Some(status.success());
        }
        if self
            .stopping
            .is_some_and(|time| time.elapsed() > Duration::from_secs(8))
        {
            let _ = self.child.kill();
            return Some(false);
        }
        None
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

#[cfg(test)]
mod tests {
    use super::*;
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
        for n in 1..101 {
            inbox.push(Event::Frame(image::RgbaImage::new(n, 1)));
        }
        assert_eq!(inbox.dropped, 99);
        assert!(matches!(inbox.events.pop_front(), Some(Event::Authorized)));
        assert!(matches!(inbox.events.pop_front(),Some(Event::Frame(f)) if f.width()==100));
        for _ in 0..32 {
            assert!(inbox.push(Event::Ready));
        }
        assert!(!inbox.push(Event::Ready));
    }
}
