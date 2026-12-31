//! Explicit development checks. Only --airplay-check may start a live receiver.
use super::{Controller, Input, Phase, Settings, Source};
use std::{
    os::windows::io::AsRawHandle,
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
    Threading::GetCurrentProcess,
};

pub fn verify(mode: &str) -> ExitCode {
    let real = mode == "--airplay-check";
    let mut c = Controller::new(Settings {
        enabled: true,
        ..Settings::default()
    });
    for i in 0..if real { 1 } else { 20 } {
        c.select(if i % 2 == 0 {
            Source::AirPlay
        } else {
            Source::Usb
        });
        let now = Instant::now();
        c.start(if real { Input::Device } else { Input::Fixture });
        while now.elapsed() < Duration::from_secs(95) {
            c.poll();
            if c.phase == Phase::List {
                c.enter();
            }
            if (real && c.phase == Phase::Listening)
                || (!real && c.phase == Phase::Live && c.dimensions() == Some((180, 320)))
            {
                break;
            }
            if matches!(c.phase, Phase::Failed(_) | Phase::Ended) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        println!(
            "{} {:?} {:?} frames={} skipped={}",
            c.source.label(),
            c.phase,
            now.elapsed(),
            c.metrics.frames,
            c.metrics.skipped
        );
        if (real && c.phase != Phase::Listening) || (!real && c.dimensions() != Some((180, 320))) {
            return ExitCode::FAILURE;
        }
        if real {
            std::thread::sleep(Duration::from_secs(3));
        }
        c.poll();
        if real && c.phase != Phase::Listening {
            return ExitCode::FAILURE;
        }
        c.stop(Phase::Idle);
        while c.active() {
            c.poll();
            std::thread::sleep(Duration::from_millis(15));
        }
        if c.picture.is_some() || c.phase != Phase::Idle {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn working_sets(c: &Controller) -> Option<(usize, usize)> {
    let child = c.child_process()?;
    let mut sizes = [0; 2];
    // SAFETY: both process handles remain valid for this query, the writable
    // structure and its size are passed together. No process memory is read.
    unsafe {
        for (index, handle) in [GetCurrentProcess(), child.as_raw_handle()]
            .into_iter()
            .enumerate()
        {
            let mut info = PROCESS_MEMORY_COUNTERS::default();
            if K32GetProcessMemoryInfo(handle, &mut info, size_of_val(&info) as u32) == 0 {
                return None;
            }
            sizes[index] = info.WorkingSetSize / 1024;
        }
    }
    Some((sizes[0], sizes[1]))
}

pub fn soak() -> ExitCode {
    let mut args = std::env::args().skip(2);
    let source = match args.next().as_deref() {
        Some("airplay") => Source::AirPlay,
        Some("usb") => Source::Usb,
        _ => return ExitCode::FAILURE,
    };
    let Some(seconds @ 1..=86400) = args.next().and_then(|s| s.parse::<u64>().ok()) else {
        return ExitCode::FAILURE;
    };
    let mut c = Controller::new(Settings {
        enabled: true,
        ..Settings::default()
    });
    c.select(source);
    c.start(Input::Soak);
    let mut live = None;
    let mut last_frame = Instant::now();
    let mut frames = 0;
    let mut dimensions = None;
    let mut changes = 0;
    let mut next_report = 0;
    loop {
        c.poll();
        match c.phase {
            Phase::List if c.can_connect() => c.enter(),
            Phase::Starting | Phase::Connecting | Phase::Listening | Phase::Pending
                if live.is_none() =>
            {
                if last_frame.elapsed() > Duration::from_secs(95) {
                    return ExitCode::FAILURE;
                }
            }
            Phase::Live => {
                let elapsed = live.get_or_insert_with(Instant::now).elapsed().as_secs();
                if last_frame.elapsed() >= Duration::from_secs(5) && frames != 0 {
                    eprintln!("No new synthetic frame for 5 seconds");
                    return ExitCode::FAILURE;
                }
                if c.metrics.frames != frames {
                    last_frame = Instant::now();
                    frames = c.metrics.frames;
                }
                if c.dimensions() != Some((1280, 720))
                    && !(source == Source::Usb && c.dimensions() == Some((720, 1280)))
                {
                    eprintln!("Unexpected synthetic size: {:?}", c.dimensions());
                    return ExitCode::FAILURE;
                }
                if dimensions != c.dimensions() {
                    if dimensions.is_some() {
                        changes += 1;
                    }
                    dimensions = c.dimensions();
                }
                if elapsed >= next_report || elapsed >= seconds {
                    let Some((app_kib, receiver_kib)) = working_sets(&c) else {
                        return ExitCode::FAILURE;
                    };
                    println!(
                        "source={source:?} synthetic_s={elapsed} frames={frames} skipped={} changes={changes} app_kib={app_kib} receiver_kib={receiver_kib}",
                        c.metrics.skipped
                    );
                    next_report = elapsed + 60;
                }
                if elapsed >= seconds {
                    break;
                }
            }
            state => {
                eprintln!("Unexpected state: {state:?}");
                return ExitCode::FAILURE;
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    c.stop(Phase::Idle);
    while c.active() {
        c.poll();
        thread::sleep(Duration::from_millis(15));
    }
    if c.phase != Phase::Idle
        || c.picture.is_some()
        || (source == Source::Usb && seconds >= 15 && changes == 0)
    {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

// An initial FPS value can outlive a stalled decoder or preview. Require
// fresh frames on both sides of each change, including manual rotation.
async fn measure_preview(
    panel: gpui::WindowHandle<super::Controls>,
    cx: &mut gpui::AsyncApp,
) -> bool {
    let snapshot = |cx: &mut gpui::AsyncApp| {
        cx.update(|cx| {
            let c = &panel.read(cx).ok()?.model;
            let m = &c.metrics;
            Some((
                (c.source, c.dimensions()?, c.turns),
                m.frames + m.skipped,
                m.submitted.get(),
                m.skipped,
                m.preview_skipped,
                m.max_ipc_gap,
                m.preview_intervals.longest.get(),
            ))
        })
    };
    let Some((key, frames, submitted, queued, pending, ..)) = snapshot(cx) else {
        return false;
    };
    let start = Instant::now();
    cx.background_executor().timer(Duration::from_secs(3)).await;
    let Some((after, next, drawn, skipped, missed, Some(ipc_gap), Some(preview_gap))) =
        snapshot(cx)
    else {
        return false;
    };
    let seconds = start.elapsed().as_secs_f64();
    if key != after || next <= frames || drawn <= submitted {
        eprintln!("No continuous preview for {key:?}");
        return false;
    }
    let (source, (width, height), turns) = key;
    println!(
        "source={} size={width}x{height} turns={turns} sample_s={seconds:.2} ipc_fps={:.2} preview_fps={:.2} queue_skipped={} preview_skipped={} session_max_ipc_gap_ms={:.1} session_max_preview_gap_ms={:.1}",
        source.label(),
        (next - frames) as f64 / seconds,
        (drawn - submitted) as f64 / seconds,
        skipped - queued,
        missed - pending,
        ipc_gap.as_secs_f64() * 1000.,
        preview_gap.as_secs_f64() * 1000.,
    );
    true
}

pub async fn exercise_ui(
    media: bool,
    panel: gpui::WindowHandle<super::Controls>,
    preview: gpui::WindowHandle<super::preview::Preview>,
    cx: &mut gpui::AsyncApp,
) -> bool {
    use Phase::{Idle, List, Live, Pending};
    use gpui::{AppContext, EntityInputHandler, Keystroke};
    let steps: &[(&str, Phase)] = if media {
        &[
            ("1", Idle),
            ("fixture", Live),
            ("r", Live),
            ("preview:m", Live),
            ("preview:ctrl-m", Live),
            ("t", Live),
            ("t", Live),
            ("f", Live),
            ("preview:escape", Live),
            ("escape", Idle),
            ("2", Idle),
            ("fixture", List),
            ("tab", List),
            ("shift-tab", List),
            ("tab", List),
            ("enter", List),
            ("f5", List),
            ("enter", Live),
            ("portrait", Live),
            ("r", Live),
            ("close", Idle),
        ]
    } else {
        &[
            ("n", Idle),
            ("ctrl-a", Idle),
            ("p", Idle),
            ("ctrl-a", Idle),
            ("compose", Idle),
            ("enter", Idle),
            ("commit", Idle),
            ("enter", Idle),
            ("l", Idle),
            ("ctrl-x", Idle),
            ("enter", Pending),
            ("escape", Idle),
            ("enter", Pending),
            ("enter", Live),
            ("r", Live),
            ("r", Live),
            ("escape", Idle),
            ("t", Idle),
            ("f", Idle),
            ("pin", Pending),
            ("preview:escape", Idle),
            ("3", Idle),
            ("pin", Pending),
            ("escape", Idle),
            ("f", Idle),
            ("t", Idle),
        ]
    };
    // Dispatch shortcuts through the same GPUI focus tree as regular input.
    // Only native IME composition and the device fixtures need direct calls.
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    let mut test_sizes = session::FORMATS.into_iter();
    for &(key, expected) in steps {
        if !matches!(
            key,
            "fixture" | "portrait" | "pin" | "compose" | "commit" | "close"
        ) {
            let (target, stroke) = match key.strip_prefix("preview:") {
                Some(stroke) => (preview.into(), stroke),
                None => (panel.into(), key),
            };
            if cx
                .update_window(target, |_, w, cx| {
                    w.dispatch_keystroke(Keystroke::parse(stroke).unwrap(), cx)
                })
                .is_err()
            {
                return false;
            }
        }
        let Ok(true) = panel.update(cx, |c, w, cx| {
            match key {
                "portrait" => {} // Wait for the USB fixture to change dimensions.
                "fixture" => {
                    c.model.start(Input::Soak);
                    cx.notify();
                }
                "pin" => {
                    // Reuse the in-memory pending session for a visual PIN check.
                    // Never start an AirPlay listener in a smoke test.
                    if c.model.source != Source::Test || c.model.active() {
                        return false;
                    }
                    c.model.start(Input::Fixture);
                    c.model.source = Source::AirPlay;
                    c.model.pin = Some(37);
                    cx.notify();
                }
                "compose" => {
                    c.replace_and_mark_text_in_range(None, "かいぎしつ", Some(5..5), w, cx);
                    return c
                        .editing
                        .as_ref()
                        .is_some_and(|e| e.marked.is_some() && !e.can_save());
                }
                "commit" => {
                    if c.editing.as_ref().is_none_or(|e| e.marked.is_none()) {
                        return false;
                    }
                    c.replace_text_in_range(None, "会議室 1", w, cx);
                    return c
                        .editing
                        .as_ref()
                        .is_some_and(|e| e.can_save() && e.text == "会議室 1");
                }
                "close" => {
                    return !c.confirm_close(cx) && c.closing && c.model.picture.is_none();
                }
                "1" => return c.model.source == Source::AirPlay,
                "2" => return c.model.source == Source::Usb,
                "3" => return c.model.source == Source::Test,
                "n" => return c.editing.is_some(),
                "ctrl-a" => {
                    return c
                        .editing
                        .as_ref()
                        .is_some_and(|e| e.selection == (0..e.text.len()));
                }
                "p" => return c.editing.as_ref().is_some_and(|e| e.text == "p"),
                "l" | "ctrl-x" => {
                    return c.model.settings.english
                        && c.model.settings.name == "会議室 1"
                        && c.editing.is_none();
                }
                "r" if media => return c.model.turns == 1,
                "enter" | "r" if !media && expected == Live => {
                    return c.model.dimensions() == test_sizes.next();
                }
                "tab" => return c.model.selected == 1 && !c.model.can_connect(),
                "shift-tab" => return c.model.selected == 0 && c.model.can_connect(),
                "preview:m" | "preview:ctrl-m" => return c.model.settings.mute,
                "preview:escape" if !media => {
                    return c.full && c.model.phase == Phase::Idle && c.model.pin.is_none();
                }
                "preview:escape" => return !c.full,
                _ => {}
            }
            true
        }) else {
            eprintln!("Action failed: {key}");
            return false;
        };
        let started = Instant::now();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let options = preview
                .update(cx, |_, w, _| super::preview::display_options(w))
                .ok()
                .flatten();
            let Some((phase, dimensions, shown, ready)) = cx.update(|cx| {
                let controls = panel.read(cx).ok()?;
                let view = preview.read(cx).ok()?;
                let m = &controls.model;
                let ready = match expected {
                    Pending if key == "pin" => {
                        m.pin_prompt().is_some_and(|(pin, _)| pin == "0037")
                            && m.settings.top
                            && controls.full
                            && options == Some((false, false))
                            && m.child_process().is_none()
                    }
                    List if matches!(key, "fixture" | "f5") => {
                        m.selected == 0 && m.devices.len() == 3 && m.can_connect()
                    }
                    Live if media => {
                        let usb_turned = m.source == Source::Usb && matches!(key, "portrait" | "r");
                        let portrait = usb_turned ^ (m.turns % 2 == 1);
                        let size = if portrait { (720, 1280) } else { (1280, 720) };
                        m.dimensions() == Some(size)
                            && m.metrics.received_fps.is_some_and(|fps| fps > 0.)
                            && m.metrics.preview_fps.is_some_and(|fps| fps > 0.)
                            && options == Some((m.settings.top, controls.full))
                    }
                    Idle => {
                        !m.active()
                            && !controls.closing
                            && m.picture.is_none()
                            && m.pin.is_none()
                            && options == Some((m.settings.top, controls.full))
                    }
                    _ => true,
                };
                Some((m.phase, m.dimensions(), view.shown, ready))
            }) else {
                return false;
            };
            if phase == expected && shown == dimensions && ready {
                println!("{key} {phase:?} {shown:?}");
                if media
                    && expected == Live
                    && matches!(key, "fixture" | "enter" | "portrait" | "r")
                    && !measure_preview(panel, cx).await
                {
                    return false;
                }
                break;
            }
            let max_secs = match key {
                "fixture" => 95,
                "portrait" => 18,
                _ => 6,
            };
            if matches!(phase, Phase::Ended | Phase::Failed(_))
                || started.elapsed() > Duration::from_secs(max_secs)
            {
                eprintln!("Failed at {key}: {phase:?} source={dimensions:?} preview={shown:?}");
                return false;
            }
        }
    }
    true
}
