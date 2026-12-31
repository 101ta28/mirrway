mod controller;
mod preview;
mod receiver;
mod settings;
use controller::{Controller, Phase};
use gpui::{
    App, Bounds, Context, FocusHandle, KeyDownEvent, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use receiver::Source;
use settings::Settings;
use std::{
    cell::Cell,
    process::ExitCode,
    rc::Rc,
    time::{Duration, Instant},
};

struct Controls {
    model: Controller,
    focus: FocusHandle,
    editing: Option<String>,
    saved: Option<bool>,
    full: bool,
    ephemeral: bool,
}
impl Controls {
    fn t(&self, j: &'static str, e: &'static str) -> &'static str {
        if self.model.settings.english { e } else { j }
    }
    fn save(&mut self) {
        if !self.ephemeral && self.model.settings.save().is_err() {
            self.saved = Some(false)
        }
    }
    fn action(&mut self, key: &str, cx: &mut Context<Self>) {
        self.saved = None;
        if let Some(name) = &mut self.editing {
            match key {
                "escape" => self.editing = None,
                "enter" if settings::valid_name(name) => {
                    self.model.settings.name = name.trim().into();
                    self.editing = None;
                    self.save();
                }
                "backspace" => {
                    name.pop();
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        let c = &mut self.model;
        let mut persist = false;
        match key {
            "1" => c.select(Source::AirPlay),
            "2" => c.select(Source::Usb),
            "3" => c.select(Source::Test),
            "e" if !c.active() => {
                c.settings.enabled = !c.settings.enabled;
                persist = true;
            }
            "n" if !c.active() => self.editing = Some(c.settings.name.clone()),
            "enter" => c.enter(),
            "escape" if c.phase != Phase::Stopping => c.stop(Phase::Idle),
            "tab" if !c.devices.is_empty() => c.selected = (c.selected + 1) % c.devices.len(),
            "r" if c.source == Source::Test => c.session.next_format(),
            "r" => {
                c.turns = (c.turns + 1) % 4;
                c.revision += 1;
            }
            "m" => {
                c.settings.mute = !c.settings.mute;
                c.volume();
                persist = true;
            }
            "up" | "down" => {
                c.settings.volume = if key == "up" {
                    (c.settings.volume + 5).min(100)
                } else {
                    c.settings.volume.saturating_sub(5)
                };
                c.settings.mute = false;
                c.volume();
                persist = true;
            }
            "f" | "f11" => self.full = !self.full,
            "t" => {
                c.settings.top = !c.settings.top;
                persist = true;
            }
            "l" => {
                c.settings.english = !c.settings.english;
                persist = true;
            }
            "d" => self.saved = Some(!self.ephemeral && settings::export(c.diagnostics()).is_ok()),
            "x" if !c.active() => {
                *c = Controller::new(Settings::default());
                self.full = false;
                persist = true;
            }
            _ => return,
        }
        if persist {
            self.save();
        }
        cx.notify();
    }
    fn button(
        &self,
        key: &'static str,
        label: impl Into<String>,
        active: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(key)
            .flex()
            .justify_center()
            .items_center()
            .h(px(38.))
            .flex_1()
            .rounded_md()
            .cursor_pointer()
            .bg(rgb(if active { 0x95f0ca } else { 0x263440 }))
            .text_color(rgb(if active { 0x10241e } else { 0xe4edf6 }))
            .hover(move |s| s.bg(rgb(if active { 0xbefade } else { 0x39485a })))
            .child(label.into())
            .on_click(cx.listener(move |this, _, _, cx| this.action(key, cx)))
    }
    fn status(&self) -> (&'static str, String) {
        let c = &self.model;
        let t = |j, e| self.t(j, e);
        let (label, hint) = match c.phase {
            Phase::Idle | Phase::Ended => (
                if c.phase == Phase::Idle {
                    t("待機中", "Idle")
                } else {
                    t("切断しました", "Disconnected")
                },
                match c.source {
                    Source::Test => t(
                        "合成映像で承認と表示を試せます。音声はありません。",
                        "Test approval and video without audio.",
                    ),
                    _ if !c.settings.enabled => t(
                        "受信を有効にしてから開始してください。",
                        "Enable reception before starting.",
                    ),
                    Source::AirPlay => t(
                        "信頼済みの隔離 LAN でのみ開始してください。",
                        "Use an isolated, trusted LAN only.",
                    ),
                    Source::Usb => t(
                        "検証用 PC で Apple Devices の認識と信頼を確認します。",
                        "Use a test PC and verify trust in Apple Devices.",
                    ),
                },
            ),
            Phase::Starting => (
                t("準備中", "Starting"),
                t("受信環境を確認しています。", "Checking the receiver."),
            ),
            Phase::Listening => (
                t("受信待機中", "Listening"),
                t(
                    "端末の「画面ミラーリング」からこの PC を選びます。",
                    "Select this PC in Screen Mirroring.",
                ),
            ),
            Phase::Pending => (
                t("承認待ち", "Pending"),
                t(
                    "30 秒以内に表示を許可してください。",
                    "Approve within 30 seconds.",
                ),
            ),
            Phase::List if c.devices.is_empty() => (
                t("USB 未検出", "No USB devices"),
                t(
                    "データ対応ケーブルと Apple Devices を確認してください。",
                    "Check the data cable and Apple Devices.",
                ),
            ),
            Phase::List => {
                return (
                    t("端末を選択", "Select device"),
                    format!(
                        "USB {} / {}   ·   {}",
                        c.selected + 1,
                        c.devices.len(),
                        match c.devices[c.selected] {
                            0 => t(
                                "信頼未確認。端末で「信頼」を選択",
                                "Trust not confirmed. Tap Trust."
                            ),
                            1 => t(
                                "ペアリング記録あり。ロック解除を確認",
                                "Paired. Check unlock."
                            ),
                            2 => t(
                                "フィルター未検出または安全性不明",
                                "Filter absent or safety unknown"
                            ),
                            _ => t(
                                "信頼済み・接続時にドライバーを確認",
                                "Paired. Driver check on connect"
                            ),
                        }
                    ),
                );
            }
            Phase::Connecting => (
                t("接続中", "Connecting"),
                t("映像の到着を待っています。", "Waiting for video."),
            ),
            Phase::Live => (
                t("表示中", "Live"),
                if c.source == Source::Test {
                    t("合成映像・音声なし", "Synthetic video · silent")
                } else {
                    t(
                        "音声出力先は Windows の既定デバイスです。",
                        "Audio requested on Windows default output.",
                    )
                },
            ),
            Phase::Stopping => (
                t("停止中", "Stopping"),
                t("接続を解放しています。", "Releasing the session."),
            ),
            Phase::Failed(code) => (
                t("接続エラー", "Connection error"),
                match code {
                    1 | 2 => t(
                        "端末のロック解除と Apple Devices を確認してください。",
                        "Check device unlock and Apple Devices.",
                    ),
                    3 => t(
                        "ドライバーを確認できません。管理者に相談してください。",
                        "Driver unavailable. Contact the administrator.",
                    ),
                    4 | 5 => t(
                        "接続終了。USB の場合は Apple Devices の認識を確認。",
                        "Check the connection and Apple Devices for USB.",
                    ),
                    10 => t(
                        "受信ツールがありません。セットアップを確認してください。",
                        "Receiver missing. Check setup.",
                    ),
                    11 => t("受信を有効にしてください。", "Enable reception first."),
                    12 => t(
                        "タイムアウトしました。もう一度開始してください。",
                        "Timed out. Start again.",
                    ),
                    _ => t(
                        "受信が停止しました。依存 DLL と接続を確認してください。",
                        "Receiver stopped. Check DLLs and connection.",
                    ),
                },
            ),
        };
        (label, hint.into())
    }
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &self.model;
        let s = &c.settings;
        let t = |j, e| self.t(j, e);
        let row = || div().flex().items_center().gap_2().w_full();
        let b = |key, label: &str, active| self.button(key, label.to_owned(), active, cx);
        let (status, hint) = self.status();
        let dims = c
            .dimensions()
            .map_or("—".into(), |(w, h)| format!("{w} × {h}"));
        let fps = c.fps.map_or("—".into(), |v| format!("{v:.1}"));
        let gain = if s.mute {
            t("消音中", "Muted").to_owned()
        } else {
            format!("{}%", s.volume)
        };
        let msg = match self.saved {
            Some(true) => t(
                "保存先  %LOCALAPPDATA%\\mirrway\\diagnostics.txt",
                "Saved to %LOCALAPPDATA%\\mirrway\\diagnostics.txt",
            ),
            Some(false) => t("保存できませんでした", "Could not save"),
            None => t(
                "遅延は未計測です。入力切替は停止後に行えます。",
                "Latency unmeasured. Stop before switching inputs.",
            ),
        };
        let root = div()
            .size_full()
            .bg(rgb(0x111821))
            .text_color(rgb(0xf2f6fa))
            .font_family("Yu Gothic UI")
            .text_sm()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if let Some(text) = &mut this.editing
                    && let Some(ch) = &e.keystroke.key_char
                    && text.len() + ch.len() <= 32
                    && ch
                        .bytes()
                        .all(|v| v.is_ascii_alphanumeric() || b" _-".contains(&v))
                {
                    text.push_str(ch);
                    cx.notify();
                    return;
                }
                if !e.is_held || matches!(e.keystroke.key.as_str(), "up" | "down" | "backspace") {
                    this.action(&e.keystroke.key, cx);
                }
            }));

        // Keep the code out of the OBS preview and independent of the panel's scroll position.
        if let Some((pin, seconds)) = c.pin_prompt() {
            let remaining = if s.english {
                format!("{seconds} seconds left")
            } else {
                format!("残り {seconds} 秒")
            };
            return root.child(
                div().id("pairing").size_full().overflow_y_scroll().child(
                    div()
                        .min_h_full()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .items_center()
                        .p_5()
                        .gap_3()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(t("AirPlay の PIN", "AirPlay PIN")),
                        )
                        .child(div().text_base().child(t(
                            "端末のパスワード欄に入力してください",
                            "Enter this code on your iPhone or iPad",
                        )))
                        .child(
                            div()
                                .w_full()
                                .max_w(px(360.))
                                .h(px(120.))
                                .flex_none()
                                .rounded_lg()
                                .bg(rgb(0x95f0ca))
                                .text_color(rgb(0x10241e))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap_3()
                                .font_family("Consolas")
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_size(px(80.))
                                .line_height(px(96.))
                                .children(pin.chars().map(|digit| div().child(digit.to_string()))),
                        )
                        .child(div().text_base().text_color(rgb(0xc2d2df)).child(remaining))
                        .child(row().max_w(px(220.)).mt_2().child(b(
                            "escape",
                            t("接続を拒否   Esc", "Decline   Esc"),
                            false,
                        ))),
                ),
            );
        }
        root.child(
            div().id("scroll").size_full().overflow_y_scroll().child(
                div()
                    .flex()
                    .flex_col()
                    .p_5()
                    .gap_3()
                    .child(
                        row()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child("mirrway"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(rgb(0x94a9ba))
                                    .child("DEV  0.1"),
                            )
                            .child(b("l", t("English   L", "日本語   L"), false)),
                    )
                    .child(
                        row()
                            .child(b("1", "AirPlay   1", c.source == Source::AirPlay))
                            .child(b("2", "USB   2", c.source == Source::Usb))
                            .child(b(
                                "3",
                                t("テスト   3", "Test   3"),
                                c.source == Source::Test,
                            )),
                    )
                    .child(
                        row()
                            .child(div().flex_1().overflow_hidden().child(
                                if let Some(name) = &self.editing {
                                    format!("{name}▏")
                                } else {
                                    s.name.clone()
                                },
                            ))
                            .child(b("n", t("名前   N", "Name   N"), false))
                            .child(b(
                                "e",
                                if s.enabled {
                                    t("受信可   E", "Enabled   E")
                                } else {
                                    t("受信オフ   E", "Disabled   E")
                                },
                                s.enabled,
                            )),
                    )
                    .child(
                        div()
                            .border_t_1()
                            .border_color(rgb(0x334150))
                            .pt_3()
                            .text_2xl()
                            .text_color(rgb(if matches!(c.phase, Phase::Failed(_)) {
                                0xffb194
                            } else {
                                0x95f0ca
                            }))
                            .child(status),
                    )
                    .child(div().min_h(px(40.)).text_color(rgb(0xc2d2df)).child(
                        if self.editing.is_some() {
                            t(
                                "半角英数字、空白、_ と - で32文字まで。",
                                "Use up to 32 ASCII letters, digits, spaces, _ or -.",
                            )
                            .into()
                        } else {
                            hint
                        },
                    ))
                    .child(
                        row()
                            .when(self.editing.is_some(), |r| {
                                r.child(b("enter", t("保存   Enter", "Save   Enter"), true))
                                    .child(b("escape", t("取消   Esc", "Cancel   Esc"), false))
                            })
                            .when(self.editing.is_none(), |r| {
                                r.when(!c.active(), |r| {
                                    r.child(b(
                                        "enter",
                                        match c.source {
                                            Source::AirPlay => {
                                                t("受信開始   Enter", "Start listening   Enter")
                                            }
                                            Source::Usb => {
                                                t("USB を検索   Enter", "Find USB devices   Enter")
                                            }
                                            Source::Test => {
                                                t("接続要求を送る   Enter", "Request test   Enter")
                                            }
                                        },
                                        true,
                                    ))
                                })
                                .when(c.phase == Phase::Pending && c.source == Source::Test, |r| {
                                    r.child(b("enter", t("許可   Enter", "Allow   Enter"), true))
                                })
                                .when(c.phase == Phase::List && c.devices.len() > 1, |r| {
                                    r.child(b("tab", t("次へ   Tab", "Next   Tab"), false))
                                })
                                .when(
                                    c.phase == Phase::List && c.devices.get(c.selected) == Some(&3),
                                    |r| {
                                        r.child(b(
                                            "enter",
                                            t("接続   Enter", "Connect   Enter"),
                                            true,
                                        ))
                                    },
                                )
                                .when(c.active(), |r| {
                                    r.child(b(
                                        "escape",
                                        if c.phase == Phase::Pending {
                                            t("拒否   Esc", "Decline   Esc")
                                        } else {
                                            t("停止   Esc", "Stop   Esc")
                                        },
                                        false,
                                    ))
                                })
                            }),
                    )
                    .child(
                        row()
                            .child(b(
                                "r",
                                if c.source == Source::Test {
                                    t("比率   R", "Ratio   R")
                                } else {
                                    t("回転   R", "Rotate   R")
                                },
                                false,
                            ))
                            .child(b("f", t("全画面   F", "Full screen   F"), self.full))
                            .child(b("t", t("最前面   T", "On top   T"), s.top)),
                    )
                    .child(
                        row()
                            .child(b("down", "−   ↓", false))
                            .child(b("m", &format!("{gain}   M"), s.mute))
                            .child(b("up", "+   ↑", false)),
                    )
                    .child(
                        div()
                            .border_t_1()
                            .border_color(rgb(0x334150))
                            .pt_3()
                            .child(format!(
                                "{dims}    ·    {fps} fps    ·    {} {}",
                                t("表示スキップ", "Skipped"),
                                c.dropped
                            )),
                    )
                    .child(
                        row()
                            .child(b("d", t("診断を保存   D", "Save diagnostics   D"), false))
                            .child(b("x", t("設定初期化   X", "Reset settings   X"), false)),
                    )
                    .child(div().text_xs().text_color(rgb(0xa8bdcc)).child(msg)),
            ),
        )
    }
}

fn options(mut bounds: Bounds<gpui::Pixels>, settings: &Settings, i: usize) -> WindowOptions {
    let min = if i == 0 {
        size(px(410.), px(430.))
    } else {
        size(px(200.), px(160.))
    };
    if let Some([x, y, w, h]) = settings.positions[i]
        && (0.0..=8192.).contains(&x)
        && (0.0..=4096.).contains(&y)
        && (200.0..=4096.).contains(&w)
        && (160.0..=4096.).contains(&h)
    {
        bounds = Bounds::new(
            gpui::point(px(x), px(y)),
            size(px(w).max(min.width), px(h).max(min.height)),
        );
    }
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(min),
        focus: i == 0,
        ..Default::default()
    }
}
fn remember(c: &mut Controls, w: &Window, index: usize) {
    if c.ephemeral || w.is_fullscreen() {
        return;
    }
    let b = w.bounds();
    c.model.settings.positions[index] = Some([
        b.origin.x.into(),
        b.origin.y.into(),
        b.size.width.into(),
        b.size.height.into(),
    ]);
    c.save();
}

fn main() -> ExitCode {
    let started = Instant::now();
    let mode = std::env::args().nth(1).unwrap_or_default();
    if matches!(mode.as_str(), "--airplay-check" | "--stress") {
        return verify(&mode);
    }
    let smoke = matches!(mode.as_str(), "--smoke" | "--media-smoke" | "--idle-smoke");
    let success = Rc::new(Cell::new(false));
    let completed = success.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        let settings = if smoke {
            Settings {
                enabled: true,
                ..Settings::default()
            }
        } else {
            Settings::load()
        };
        let mut bounds = Bounds::centered(None, size(px(1060.), px(610.)), cx);
        bounds.size.width = px(434.);
        let panel_options = options(bounds, &settings, 0);
        bounds.origin.x += px(450.);
        bounds.size = size(px(610.), px(390.));
        let preview_options = options(bounds, &settings, 1);
        let controls = cx.new(|cx| Controls {
            model: Controller::new(settings),
            focus: cx.focus_handle(),
            editing: None,
            saved: None,
            full: false,
            ephemeral: smoke,
        });
        let model = controls.clone();
        let preview = cx.open_window(preview_options, move |w, cx| preview::open(model, w, cx));
        let timer = controls.downgrade();
        let main = cx.open_window(panel_options, move |w, cx| {
            w.set_window_title("mirrway");
            controls.read(cx).focus.clone().focus(w, cx);
            controls.update(cx, |_, cx| {
                cx.observe_window_bounds(w, |c, w, _| remember(c, w, 0))
                    .detach()
            });
            controls
        });
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.spawn(async move |cx| {
            loop {
                let active = timer.update(cx, |c, cx| {
                    if c.model.poll() {
                        cx.notify();
                    }
                    c.model.active()
                });
                let Ok(active) = active else { break };
                cx.background_executor()
                    .timer(Duration::from_millis(if active { 15 } else { 200 }))
                    .await;
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            let (Ok(preview), Ok(panel)) = (preview.await, main.await) else {
                eprintln!("Window creation failed");
                cx.update(|cx| cx.quit());
                return;
            };
            if mode == "--idle-smoke" {
                println!("windows_open_ms={}", started.elapsed().as_millis());
                cx.background_executor()
                    .timer(Duration::from_secs(12))
                    .await;
                completed.set(cx.update(|cx| panel.read(cx).unwrap().model.phase == Phase::Idle));
                cx.update(|cx| cx.quit());
                return;
            }
            if smoke {
                let steps = if mode == "--smoke" {
                    vec!["enter", "enter", "r", "r", "escape"]
                } else {
                    vec![
                        "1", "fixture", "r", "m", "t", "t", "f", "f", "escape", "2", "fixture",
                        "enter", "r", "escape",
                    ]
                };
                for key in steps {
                    panel
                        .update(cx, |c, _, cx| {
                            if key == "fixture" {
                                c.model.start(true);
                                cx.notify()
                            } else {
                                c.action(key, cx)
                            }
                        })
                        .unwrap();
                    for _ in 0..1800 {
                        cx.background_executor()
                            .timer(Duration::from_millis(50))
                            .await;
                        if cx.update(|cx| {
                            let c = &panel.read(cx).unwrap().model;
                            if key == "fixture"
                                && c.source == Source::AirPlay
                                && matches!(c.phase, Phase::Listening | Phase::Pending)
                            {
                                return false;
                            }
                            !matches!(
                                c.phase,
                                Phase::Starting | Phase::Connecting | Phase::Stopping
                            )
                        }) {
                            break;
                        }
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    let (phase, expected, actual) = cx.update(|cx| {
                        let c = &panel.read(cx).unwrap().model;
                        (
                            c.phase,
                            if c.phase == Phase::Live {
                                c.dimensions()
                            } else {
                                None
                            },
                            preview.read(cx).unwrap().shown,
                        )
                    });
                    println!("{key} {phase:?} {actual:?}");
                    if expected != actual
                        || matches!(
                            phase,
                            Phase::Failed(_)
                                | Phase::Stopping
                                | Phase::Starting
                                | Phase::Connecting
                        )
                        || (key == "r" && actual.is_none())
                    {
                        cx.update(|cx| cx.quit());
                        return;
                    }
                }
                cx.update(|cx| cx.quit());
            }
            completed.set(true);
        })
        .detach();
        cx.activate(true);
    });
    if success.get() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn verify(mode: &str) -> ExitCode {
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
        c.start(!real);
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
            c.frames,
            c.dropped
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
