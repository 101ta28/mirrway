mod checks;
mod controller;
mod editor;
mod guidance;
mod media;
mod power;
mod preview;
mod receiver;
mod settings;
use controller::{Controller, Phase};
use gpui::{
    App, Bounds, Context, FocusHandle, KeyDownEvent, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use receiver::{AudioStatus, Input, Source};
use settings::Settings;
use std::{
    cell::Cell,
    process::ExitCode,
    rc::Rc,
    time::{Duration, Instant},
};

struct FrameReady;
impl gpui::EventEmitter<FrameReady> for Controls {}

struct Controls {
    model: Controller,
    focus: FocusHandle,
    editing: Option<editor::Editor>,
    saved: Option<bool>,
    full: bool,
    ephemeral: bool,
    closing: bool,
    moved: Option<Instant>,
    device_scroll: gpui::ScrollHandle,
}
impl Controls {
    fn t(&self, j: &'static str, e: &'static str) -> &'static str {
        if self.model.settings.english { e } else { j }
    }
    fn confirm_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.moved.is_some() {
            self.save();
        }
        if self.model.active() && self.model.phase != Phase::Stopping {
            self.model.stop(Phase::Idle);
        }
        self.closing = self.model.phase == Phase::Stopping;
        if self.closing {
            self.full = false;
            cx.notify();
        }
        !self.closing
    }

    fn save(&mut self) {
        self.moved = None;
        if !self.ephemeral && self.model.settings.save().is_err() {
            self.saved = Some(false)
        }
    }
    fn action(&mut self, key: &str, cx: &mut Context<Self>) {
        self.saved = None;
        if let Some(name) = &mut self.editing {
            match key {
                "escape" => self.editing = None,
                "enter" if name.can_save() => {
                    self.model.settings.name = name.text.trim().into();
                    self.editing = None;
                    self.save();
                }
                _ => name.key(key),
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
            "n" if !c.active() => self.editing = Some(editor::Editor::new(c.settings.name.clone())),
            "enter" if !self.ephemeral || c.source == Source::Test || c.phase == Phase::List => {
                c.enter()
            }
            "escape" if c.phase != Phase::Stopping => c.stop(Phase::Idle),
            "tab" | "shift-tab" if c.phase == Phase::List && !c.devices.is_empty() => {
                let count = c.devices.len();
                let step = if key == "shift-tab" { count - 1 } else { 1 };
                c.selected = (c.selected + step) % count;
                self.device_scroll.scroll_to_item(c.selected);
            }
            "f5" if c.phase == Phase::List => {
                self.device_scroll.scroll_to_item(0);
                c.rescan();
            }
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
        let disabled = (self.model.active() && matches!(key, "1" | "2" | "3" | "n" | "x" | "e"))
            || (key == "escape" && self.model.phase == Phase::Stopping);
        div()
            .id(key)
            .flex()
            .justify_center()
            .items_center()
            .h(px(38.))
            .flex_1()
            .rounded_md()
            .bg(rgb(if active { 0x95f0ca } else { 0x263440 }))
            .text_color(rgb(if active { 0x10241e } else { 0xe4edf6 }))
            .child(label.into())
            .when(disabled && !active, |b| b.opacity(0.55))
            .when(!disabled, |b| {
                b.cursor_pointer()
                    .hover(move |s| s.bg(rgb(if active { 0xbefade } else { 0x39485a })))
                    .on_click(cx.listener(move |this, _, _, cx| this.action(key, cx)))
            })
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
                        "受信はオフです。有効にした後、Enter で開始できます。",
                        "Reception is off. Enable it, then press Enter to start.",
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
            Phase::Listening => {
                return (
                    t("受信待機中", "Listening"),
                    if c.settings.english {
                        format!(
                            "Choose “{}” in Screen Mirroring. Missing? Check the LAN, firewall and client isolation, or use USB.",
                            c.settings.name
                        )
                    } else {
                        format!(
                            "「画面ミラーリング」で「{}」を選びます。表示されないときは同じ LAN か、端末間通信やファイアウォールに制限がないか確認してください。USB 接続も使えます。",
                            c.settings.name
                        )
                    },
                );
            }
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
                    "充電専用ケーブルの可能性があります。データ対応ケーブルと別の USB ポートを試し、Apple Devices での認識を確認してください。",
                    "The cable may be charge-only. Try a data cable, another USB port and check Apple Devices.",
                ),
            ),
            Phase::List => (
                t("USB 端末を選択", "Select a USB device"),
                self.device_status(c.devices[c.selected].readiness).1,
            ),
            Phase::Connecting => (
                t("接続中", "Connecting"),
                t("映像の到着を待っています。", "Waiting for video."),
            ),
            Phase::Live => (
                t("表示中", "Live"),
                if c.source == Source::Test {
                    t("合成映像・音声なし", "Synthetic video · silent")
                } else if c.audio_status == Some(AudioStatus::OutputError) {
                    t(
                        "音声出力エラー。Windows の出力先を確認し、直らない場合は再接続してください。",
                        "Audio output error. Check the Windows output device. Reconnect if the error persists.",
                    )
                } else if c.audio_status == Some(AudioStatus::OutputStarted) {
                    t(
                        "Windows の既定デバイスで音声出力を開始しました。",
                        "Audio output started on the Windows default device.",
                    )
                } else if c.audio_status.is_none() {
                    t(
                        "端末からの音声データはまだ確認できていません。",
                        "No audio packets observed yet.",
                    )
                } else {
                    t(
                        "音声データ受信済み。出力先は Windows の既定デバイスです。",
                        "Audio packets received. Output requested on Windows default device.",
                    )
                },
            ),
            Phase::Stopping => (
                t("停止中", "Stopping"),
                if c.source == Source::Usb {
                    t(
                        "USB の停止と復旧を待っています。ケーブルはそのままにしてください。",
                        "Waiting for USB shutdown and recovery. Leave the cable connected.",
                    )
                } else {
                    t("接続を解放しています。", "Releasing the session.")
                },
            ),
            Phase::Failed(code) => (t("接続エラー", "Connection error"), self.recovery(code)),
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
        let needs_enable = !s.enabled && c.source != Source::Test && !c.active();
        let dims = c
            .dimensions()
            .map_or("—".into(), |(w, h)| format!("{w} × {h}"));
        let rate = |fps: Option<f32>| fps.map_or("—".into(), |v| format!("{v:.1}"));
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
                let key = e.keystroke.key.as_str();
                let modifiers = e.keystroke.modifiers;
                if let Some(editor) = &mut this.editing {
                    if modifiers == gpui::Modifiers::control() && key == "v" {
                        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                            editor.replace(None, text.trim(), false);
                        }
                    } else if modifiers == gpui::Modifiers::control() && key == "a" {
                        editor.key("select-all");
                    } else if !modifiers.modified() && editor.marked.is_none() {
                        this.action(key, cx);
                    }
                    cx.notify();
                    return;
                }
                if e.is_held && !matches!(key, "up" | "down") {
                    return;
                }
                // A modified shortcut such as Ctrl+X must not reset settings.
                if modifiers == gpui::Modifiers::shift() && key == "tab" {
                    this.action("shift-tab", cx);
                } else if !modifiers.modified() {
                    this.action(key, cx);
                }
            }));

        if let Some(editor) = &self.editing {
            let focus = self.focus.clone();
            let view = cx.entity();
            let highlight = editor
                .marked
                .clone()
                .unwrap_or_else(|| editor.selection.clone());
            let text = &editor.text;
            let ok = editor.can_save();
            let help = if editor.marked.is_some() {
                t("変換を確定してください。", "Finish composing your name.")
            } else if editor.exceeds_limit() {
                t(
                    "名前が長すぎます。全角の目安は 16 文字です。",
                    "Name too long. Use up to 32 characters and 48 UTF-8 bytes.",
                )
            } else if !ok {
                t(
                    "名前を入力してください。記号は _ と - が使えます。先頭に - は使えません。",
                    "Use letters, digits, spaces, _ or -. Do not start with -.",
                )
            } else {
                t(
                    "日本語や英数字、空白、_ と - が使えます。",
                    "Use letters, numbers, spaces, _ and -.",
                )
            };
            return root.child(
                div().id("edit-name").size_full().overflow_y_scroll().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .p_5()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(t("AirPlay の受信機名", "AirPlay receiver name")),
                        )
                        .child(t(
                            "「画面ミラーリング」の一覧に表示する名前です。",
                            "This name appears in Screen Mirroring.",
                        ))
                        .child(
                            row()
                                .relative()
                                .gap_0()
                                .bg(rgb(0x202e3c))
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(if ok || editor.marked.is_some() {
                                    0x95f0ca
                                } else {
                                    0xffb194
                                }))
                                .p_3()
                                .min_h(px(50.))
                                .overflow_hidden()
                                .child(text[..highlight.start].to_owned())
                                .when(!highlight.is_empty(), |r| {
                                    r.child(
                                        div()
                                            .bg(rgb(0x395d63))
                                            .child(text[highlight.clone()].to_owned()),
                                    )
                                })
                                .child(div().w(px(2.)).h(px(20.)).bg(rgb(0x95f0ca)))
                                .child(text[highlight.end..].to_owned())
                                .child(
                                    gpui::canvas(
                                        |_, _, _| (),
                                        move |bounds, _, w, cx| {
                                            w.handle_input(
                                                &focus,
                                                gpui::ElementInputHandler::new(bounds, view),
                                                cx,
                                            );
                                        },
                                    )
                                    .absolute()
                                    .inset_0()
                                    .size_full(),
                                ),
                        )
                        .child(div().text_color(rgb(0xc2d2df)).child(help))
                        .child(
                            row()
                                .when(ok, |r| {
                                    r.child(b("enter", t("保存   Enter", "Save   Enter"), true))
                                })
                                .child(b("escape", t("取消   Esc", "Cancel   Esc"), false)),
                        )
                        .child(div().text_xs().text_color(rgb(0xa8bdcc)).child(t(
                            "Ctrl+A  全選択     Ctrl+V  貼り付け",
                            "Ctrl+A  Select all     Ctrl+V  Paste",
                        ))),
                ),
            );
        }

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
                                    .child(concat!("DEV  ", env!("CARGO_PKG_VERSION"))),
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
                    .when(!c.active() || c.source != Source::Usb, |panel| {
                        panel.child(
                            row()
                                .child(div().flex_1().truncate().child(s.name.clone()))
                                .child(b("n", t("名前   N", "Name   N"), false))
                                .when(!needs_enable, |r| {
                                    r.child(b(
                                        "e",
                                        if s.enabled {
                                            t("受信可   E", "Enabled   E")
                                        } else {
                                            t("受信オフ   E", "Disabled   E")
                                        },
                                        s.enabled,
                                    ))
                                }),
                        )
                    })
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
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(status)
                            .when(c.phase == Phase::List && c.devices.len() > 1, |r| {
                                r.child(div().text_sm().text_color(rgb(0xb8c6d6)).child(format!(
                                    "Tab    {} / {}",
                                    c.selected + 1,
                                    c.devices.len()
                                )))
                            }),
                    )
                    .when(c.phase == Phase::List && !c.devices.is_empty(), |panel| {
                        panel.child(
                            div()
                                .id("devices")
                                .max_h(px(120.))
                                .track_scroll(&self.device_scroll)
                                .overflow_y_scroll()
                                .children(c.devices.iter().enumerate().map(|(i, device)| {
                                    let selected = i == c.selected;
                                    let label = self.device_status(device.readiness).0;
                                    div()
                                        .id(("usb-device", i))
                                        .flex()
                                        .items_center()
                                        .min_h(px(36.))
                                        .px_3()
                                        .mb_1()
                                        .cursor_pointer()
                                        .rounded_md()
                                        .bg(rgb(if selected { 0x21483f } else { 0x1b2936 }))
                                        .text_color(rgb(if selected { 0x95f0ca } else { 0xe4edf6 }))
                                        .child(format!("{} {}   ·   {label}", device.family, i + 1))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if this.model.phase == Phase::List
                                                && i < this.model.devices.len()
                                            {
                                                this.model.selected = i;
                                                this.device_scroll.scroll_to_item(i);
                                                cx.notify();
                                            }
                                        }))
                                })),
                        )
                    })
                    .child(
                        div()
                            .min_h(px(40.))
                            .text_color(rgb(
                                if c.phase == Phase::Live
                                    && c.audio_status == Some(AudioStatus::OutputError)
                                {
                                    0xffb194
                                } else {
                                    0xc2d2df
                                },
                            ))
                            .child(hint),
                    )
                    .child(
                        row()
                            .when(needs_enable, |r| {
                                r.child(b(
                                    "e",
                                    t("受信を有効にする   E", "Enable reception   E"),
                                    true,
                                ))
                            })
                            .when(!needs_enable && !c.active(), |r| {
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
                            .when(c.phase == Phase::List, |r| {
                                r.child(b("f5", t("再検索   F5", "Rescan   F5"), false))
                            })
                            .when(c.can_connect(), |r| {
                                r.child(b("enter", t("接続   Enter", "Connect   Enter"), true))
                            })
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
                                "{dims}    ·    {} {}    ·    {} {} fps    ·    {} {}",
                                t("受信", "In"),
                                rate(c.metrics.received_fps),
                                t("描画", "Preview"),
                                rate(c.metrics.preview_fps),
                                t("スキップ", "Skipped"),
                                c.metrics.skipped + c.metrics.preview_skipped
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

fn options(
    mut bounds: Bounds<gpui::Pixels>,
    settings: &Settings,
    i: usize,
    cx: &App,
) -> WindowOptions {
    let min = if i == 0 {
        size(px(410.), px(430.))
    } else {
        size(px(200.), px(160.))
    };
    let mut display = cx.primary_display();
    if let Some([x, y, w, h]) = settings.positions[i]
        && w >= 200.
        && h >= 160.
        && [x, y, w, h].iter().all(|n| n.is_finite())
    {
        let saved = Bounds::new(gpui::point(px(x), px(y)), size(px(w), px(h)));
        if let Some(screen) = cx
            .displays()
            .into_iter()
            .find(|d| d.bounds().contains(&saved.center()))
        {
            display = Some(screen);
            bounds = saved;
        }
    }
    if let Some(d) = &display {
        bounds = fit_window(bounds, d.visible_bounds(), min);
    }
    WindowOptions {
        display_id: display.map(|d| d.id()),
        window_bounds: Some(if settings.maximized[i] {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        }),
        window_min_size: Some(min),
        focus: i == 0,
        ..Default::default()
    }
}
fn fit_window(
    mut bounds: Bounds<gpui::Pixels>,
    screen: Bounds<gpui::Pixels>,
    min: gpui::Size<gpui::Pixels>,
) -> Bounds<gpui::Pixels> {
    // Use the monitor's logical coordinates, including negative origins.
    bounds.size.width = bounds.size.width.min(screen.size.width).max(min.width);
    bounds.size.height = bounds.size.height.min(screen.size.height).max(min.height);
    bounds.origin.x = bounds
        .origin
        .x
        .min(screen.right() - bounds.size.width)
        .max(screen.left());
    bounds.origin.y = bounds
        .origin
        .y
        .min(screen.bottom() - bounds.size.height)
        .max(screen.top());
    bounds
}
fn remember(c: &mut Controls, w: &Window, index: usize) {
    if c.ephemeral || w.is_fullscreen() {
        return;
    }
    let placement = w.window_bounds();
    let b = placement.get_bounds();
    let position = [
        b.origin.x.into(),
        b.origin.y.into(),
        b.size.width.into(),
        b.size.height.into(),
    ];
    if !settings::valid_position(&position) {
        return;
    }
    let position = Some(position);
    let maximized = matches!(placement, WindowBounds::Maximized(_));
    let s = &mut c.model.settings;
    if position == s.positions[index] && maximized == s.maximized[index] {
        return;
    }
    s.positions[index] = position;
    s.maximized[index] = maximized;
    c.moved = Some(Instant::now());
}

fn handle_close(panel: &gpui::Entity<Controls>, w: &Window, cx: &App) {
    let weak = panel.downgrade();
    w.on_window_should_close(cx, move |_, cx| {
        weak.update(cx, |c, cx| c.confirm_close(cx)).unwrap_or(true)
    });
}

fn main() -> ExitCode {
    let started = Instant::now();
    let _notifications = power::Notifications::register();
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode == "--soak" {
        return checks::soak();
    }
    if matches!(mode.as_str(), "--airplay-check" | "--stress") {
        return checks::verify(&mode);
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
        let panel_options = options(bounds, &settings, 0, cx);
        bounds.origin.x += px(450.);
        bounds.size = size(px(610.), px(390.));
        let preview_options = options(bounds, &settings, 1, cx);
        let controls = cx.new(|cx| Controls {
            model: Controller::new(settings),
            focus: cx.focus_handle(),
            editing: None,
            saved: None,
            full: false,
            ephemeral: smoke,
            closing: false,
            moved: None,
            device_scroll: gpui::ScrollHandle::new(),
        });
        let model = controls.clone();
        let preview = cx.open_window(preview_options, move |w, cx| preview::open(model, w, cx));
        let timer = controls.downgrade();
        let main = cx.open_window(panel_options, move |w, cx| {
            w.set_window_title("mirrway");
            handle_close(&controls, w, cx);
            let mut awaiting_pin = false;
            w.observe(&controls, cx, move |panel, w, cx| {
                let pairing = panel.read(cx).model.pin.is_some();
                if pairing && !awaiting_pin {
                    preview::reveal_panel(w);
                }
                awaiting_pin = pairing;
            })
            .detach();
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
                let state = timer.update(cx, |c, cx| {
                    let revision = c.model.revision;
                    let mut changed = c.model.poll();
                    if c.moved
                        .is_some_and(|t| t.elapsed() >= Duration::from_millis(350))
                    {
                        c.save();
                        changed |= c.saved == Some(false);
                    }
                    if c.closing && !c.model.active() {
                        c.closing = false;
                        if !c.ephemeral && !matches!(c.model.phase, Phase::Failed(_)) {
                            cx.quit();
                        }
                    }
                    if changed {
                        cx.notify();
                    } else if revision != c.model.revision {
                        cx.emit(FrameReady);
                    }
                    (c.model.active(), c.model.updates())
                });
                let Ok((active, updates)) = state else { break };
                // Timeouts, power changes and deferred settings saves must still
                // be handled when no frames or control events arrive.
                if let Some(updates) = updates {
                    let tick = cx.background_executor().timer(Duration::from_millis(100));
                    let _ = futures::future::select(std::pin::pin!(updates.recv()), tick).await;
                } else {
                    cx.background_executor()
                        .timer(Duration::from_millis(if active { 15 } else { 200 }))
                        .await;
                }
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
                completed
                    .set(checks::exercise_ui(mode == "--media-smoke", panel, preview, cx).await);
                cx.update(|cx| cx.quit());
                return;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_keeps_negative_coordinates_and_clamps_to_the_work_area() {
        let rect = |x, y, w, h| Bounds::new(gpui::point(px(x), px(y)), size(px(w), px(h)));
        let left = rect(-1280., -200., 1280., 900.);
        let min = size(px(410.), px(430.));
        let valid = rect(-1200., -160., 434., 610.);
        assert_eq!(fit_window(valid, left, min), valid);
        assert_eq!(
            fit_window(rect(-200., 500., 320., 220.), left, min),
            rect(-410., 270., 410., 430.)
        );
        assert_eq!(
            fit_window(rect(-1320., -300., 1500., 1050.), left, min),
            left
        );
    }
}
