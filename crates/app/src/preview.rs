use super::{Controls, Source, remember};
use gpui::{
    App, Context, Entity, FocusHandle, KeyDownEvent, RenderImage, Window, div, img, prelude::*, px,
    rgb,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{sync::Arc, time::Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Preview {
    panel: Entity<Controls>,
    focus: FocusHandle,
    image: Option<Arc<RenderImage>>,
    revision: u64,
    top: bool,
    full: bool,
    pub shown: Option<(u32, u32)>,
}

pub fn open(panel: Entity<Controls>, w: &mut Window, cx: &mut App) -> Entity<Preview> {
    w.set_window_title("mirrway Preview");
    super::handle_close(&panel, w, cx);
    cx.new(|cx: &mut Context<Preview>| {
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&panel, |_, _, _: &super::FrameReady, cx| cx.notify())
            .detach();
        cx.observe_window_bounds(w, |this, w, cx| {
            this.panel.update(cx, |c, _| remember(c, w, 1))
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        Preview {
            panel,
            focus,
            image: None,
            revision: 0,
            top: false,
            full: false,
            shown: None,
        }
    })
}
// Leave the OBS window free of controls and PINs. Notify only our own
// control window, once per request, without keyboard input or a focus loop.
pub fn reveal_panel(w: &Window) {
    if let Ok(handle) = HasWindowHandle::window_handle(w)
        && let RawWindowHandle::Win32(raw) = handle.as_raw()
    {
        // SAFETY: the HWND belongs to this live window on its UI thread.
        unsafe {
            let hwnd = raw.hwnd.get() as _;
            if IsIconic(hwnd) != 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
            }
            SetWindowPos(
                hwnd,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            if GetForegroundWindow() != hwnd {
                FlashWindowEx(&FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32,
                    hwnd,
                    dwFlags: FLASHW_TRAY,
                    uCount: 3,
                    dwTimeout: 0,
                });
            }
        }
    }
}

pub fn display_options(w: &Window) -> Option<(bool, bool)> {
    let handle = HasWindowHandle::window_handle(w).ok()?;
    let RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return None;
    };
    // SAFETY: read only this app's live preview window style.
    let style = unsafe { GetWindowLongPtrW(raw.hwnd.get() as _, GWL_EXSTYLE) };
    Some((style as u32 & WS_EX_TOPMOST != 0, w.is_fullscreen()))
}

impl Render for Preview {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.panel.read(cx);
        let m = &c.model;
        let pairing = m.pin.is_some();
        let full = c.full && !pairing;
        let top = m.settings.top && !pairing;
        if full != self.full {
            w.toggle_fullscreen();
            self.full = full;
        }
        if top != self.top
            && let Ok(handle) = HasWindowHandle::window_handle(&*w)
            && let RawWindowHandle::Win32(hwnd) = handle.as_raw()
        {
            // SAFETY: use the borrowed native handle only for this window, on its UI thread.
            if unsafe {
                SetWindowPos(
                    hwnd.hwnd.get() as _,
                    if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            } != 0
            {
                self.top = top;
            }
        }
        let output = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x05080c))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.is_held || e.keystroke.modifiers.modified() {
                    return;
                }
                let key = e.keystroke.key.as_str();
                if matches!(
                    key,
                    "f" | "f11" | "escape" | "t" | "r" | "m" | "up" | "down"
                ) {
                    this.panel.update(cx, |c, cx| {
                        // While pairing, fullscreen is suspended even if requested.
                        // Esc must decline the request in either window.
                        let leave_fullscreen = key == "escape" && c.full && c.model.pin.is_none();
                        c.action(if leave_fullscreen { "f" } else { key }, cx)
                    });
                }
            }));
        if self.revision != m.revision {
            if let Some(old) = self.image.take() {
                let _ = w.drop_image(old);
            }
            self.revision = m.revision;
            if let Some(frame) = &m.picture {
                self.image = Some(frame.image(m.turns));
            }
        }
        let area = w.viewport_size();
        self.shown = None;
        if let Some(frame) = &self.image
            && let Some(picture) = &m.picture
            && let Some((width, height)) = m.dimensions()
        {
            m.metrics.submit(picture, Instant::now());
            self.shown = Some((width, height));
            let (a, b) = session::fit(area.width.into(), area.height.into(), width, height);
            return output.child(img(frame.clone()).w(px(a)).h(px(b)));
        }
        if m.source == Source::Test
            && let Some((width, height, phase)) = m.session.frame(Instant::now())
        {
            self.shown = Some((width, height));
            w.request_animation_frame();
            let (a, b) = session::fit(area.width.into(), area.height.into(), width, height);
            let bars = [
                0xf3f4eb, 0xfddb57, 0x3bd8db, 0x40cd87, 0xda57b7, 0xef5847, 0x435fde, 0x172232,
            ];
            let side = a.min(b) * 0.1;
            return output.child(
                div()
                    .relative()
                    .flex()
                    .w(px(a))
                    .h(px(b))
                    .overflow_hidden()
                    .children(bars.map(|color| div().flex_1().h_full().bg(rgb(color))))
                    .child(
                        div()
                            .absolute()
                            .top(px(b * 0.7))
                            .w_full()
                            .h(px(b * 0.2))
                            .bg(rgb(0x10151e))
                            .child(
                                div()
                                    .absolute()
                                    .left(px((a - side) * phase))
                                    .top(px((b * 0.2 - side) / 2.))
                                    .size(px(side))
                                    .bg(rgb(0xffffff)),
                            ),
                    ),
            );
        }
        let disconnected = matches!(m.phase, super::Phase::Ended | super::Phase::Failed(_));
        output
            .text_color(rgb(0xb8c6d6))
            .font_family("Yu Gothic UI")
            .child(if disconnected {
                c.t(
                    "映像なし · 操作画面から再接続",
                    "No video · Reconnect in mirrway",
                )
            } else {
                c.t("映像待機中", "Waiting for video")
            })
    }
}
