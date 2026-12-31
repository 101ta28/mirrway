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
    cx.new(|cx: &mut Context<Preview>| {
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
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
impl Render for Preview {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.panel.read(cx);
        let m = &c.model;
        if c.full != self.full {
            w.toggle_fullscreen();
            self.full = c.full;
        }
        if m.settings.top != self.top
            && let Ok(handle) = HasWindowHandle::window_handle(&*w)
            && let RawWindowHandle::Win32(hwnd) = handle.as_raw()
        {
            // SAFETY: use the borrowed native handle only for this window, on its UI thread.
            let top = m.settings.top;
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
                if e.is_held {
                    return;
                }
                let key = e.keystroke.key.as_str();
                if matches!(
                    key,
                    "f" | "f11" | "escape" | "t" | "r" | "m" | "up" | "down"
                ) {
                    this.panel.update(cx, |c, cx| {
                        c.action(if key == "escape" && c.full { "f" } else { key }, cx)
                    });
                }
            }));
        if self.revision != m.revision {
            if let Some(old) = self.image.take() {
                let _ = w.drop_image(old);
            }
            self.revision = m.revision;
            if let Some(frame) = &m.picture {
                let rotated = match m.turns {
                    1 => image::imageops::rotate90(frame),
                    2 => image::imageops::rotate180(frame),
                    3 => image::imageops::rotate270(frame),
                    _ => frame.clone(),
                };
                self.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(rotated)])));
            }
        }
        let area = w.viewport_size();
        self.shown = None;
        if let Some(frame) = &self.image
            && let Some((width, height)) = m.dimensions()
        {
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
        output
            .text_color(rgb(0xb8c6d6))
            .child(c.t("映像待機中", "Waiting for video"))
    }
}
