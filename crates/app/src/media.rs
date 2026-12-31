//! Decoded BGRA and counters for this receiver only. No media is serialized.
use gpui::RenderImage;
use image::{ImageBuffer, Rgba, RgbaImage, imageops};
use std::{
    cell::Cell,
    sync::Arc,
    time::{Duration, Instant},
};

// A quarter turn writes columns of the input as rows of the output.
// Gather eight columns at a time in a small buffer to avoid striding
// through the entire destination for every input row. Preserve BGRA.
fn quarter_turn(bytes: &[u8], width: u32, height: u32, clockwise: bool) -> RgbaImage {
    const COLUMNS: usize = 8;
    let (w, h) = (width as usize, height as usize);
    let pixels = bytes.as_chunks::<4>().0;
    let mut output = Vec::with_capacity(bytes.len());
    let mut strip = vec![[0u8; 4]; COLUMNS * h];
    for x in (0..w).step_by(COLUMNS) {
        let count = COLUMNS.min(w - x);
        let rows = &mut strip[..count * h];
        for (y, input) in pixels.chunks_exact(w).enumerate() {
            let lines = rows.chunks_exact_mut(h);
            if clockwise {
                for (pixel, row) in input[x..x + count].iter().zip(lines) {
                    row[h - 1 - y] = *pixel;
                }
            } else {
                for (pixel, row) in input[w - x - count..w - x].iter().rev().zip(lines) {
                    row[y] = *pixel;
                }
            }
        }
        output.extend_from_slice(rows.as_flattened());
    }
    RgbaImage::from_raw(height, width, output).expect("quarter turn preserves the number of pixels")
}

pub struct Picture {
    size: (u32, u32),
    original: Arc<RenderImage>,
    received: Instant,
    submitted: Cell<bool>,
}

impl Picture {
    pub fn new(data: RgbaImage, received: Instant) -> Self {
        // Both native receivers and GPUI use BGRA. Keep the same allocation
        // through to the renderer when no manual rotation is requested.
        Self {
            size: data.dimensions(),
            original: Arc::new(RenderImage::new(vec![image::Frame::new(data)])),
            received,
            submitted: Cell::new(false),
        }
    }

    pub fn dimensions(&self, turns: u8) -> (u32, u32) {
        if turns % 2 == 1 {
            (self.size.1, self.size.0)
        } else {
            self.size
        }
    }

    pub fn image(&self, turns: u8) -> Arc<RenderImage> {
        if turns == 0 {
            return self.original.clone();
        }
        let (w, h) = self.size;
        let bytes = self.original.as_bytes(0).unwrap();
        let rotated = match turns {
            1 | 3 => quarter_turn(bytes, w, h, turns == 1),
            2 => {
                let pixels = ImageBuffer::<Rgba<u8>, _>::from_raw(w, h, bytes)
                    .expect("picture dimensions match its single BGRA frame");
                imageops::rotate180(&pixels)
            }
            _ => return self.original.clone(),
        };
        Arc::new(RenderImage::new(vec![image::Frame::new(rotated)]))
    }
}

/// Intervals between consecutive frames, independent of the FPS sampling window.
#[derive(Default)]
pub struct FrameIntervals {
    previous: Cell<Option<Instant>>,
    pub longest: Cell<Option<Duration>>,
}

impl FrameIntervals {
    pub fn record(&self, now: Instant) {
        if let Some(previous) = self.previous.replace(Some(now)) {
            let gap = now.saturating_duration_since(previous);
            self.longest.set(self.longest.get().max(Some(gap)));
        }
    }
}

#[derive(Default)]
pub struct Metrics {
    pub frames: u64,
    pub skipped: u64,
    pub preview_skipped: u64,
    pub submitted: Cell<u64>,
    pub received_fps: Option<f32>,
    pub preview_fps: Option<f32>,
    pub last_wait: Cell<Option<Duration>>,
    pub max_ipc_gap: Option<Duration>,
    pub preview_intervals: FrameIntervals,
    sample: Option<(Instant, u64, u64)>,
}

impl Metrics {
    pub fn received(&mut self, now: Instant) {
        // A frame can also be replaced after leaving the IPC queue, e.g.
        // while GPUI is waiting to repaint a minimized preview.
        self.preview_skipped = self.frames - self.submitted.get();
        self.frames += 1;
        self.sample.get_or_insert((now, 0, 0));
    }

    // A redraw of the same picture (e.g. resize or manual rotation) is not a new frame.
    pub fn submit(&self, picture: &Picture, now: Instant) {
        if !picture.submitted.replace(true) {
            self.preview_intervals.record(now);
            self.submitted.set(self.submitted.get() + 1);
            self.last_wait
                .set(Some(now.saturating_duration_since(picture.received)));
        }
    }

    pub fn sample(&mut self, now: Instant) -> bool {
        let Some((start, input, output)) = self.sample else {
            return false;
        };
        let elapsed = now.saturating_duration_since(start);
        if elapsed < Duration::from_secs(1) {
            return false;
        }
        let received = self.frames + self.skipped;
        let submitted = self.submitted.get();
        self.received_fps = Some((received - input) as f32 / elapsed.as_secs_f32());
        self.preview_fps = Some((submitted - output) as f32 / elapsed.as_secs_f32());
        self.sample = Some((now, received, submitted));
        true
    }

    pub fn stop(&mut self) {
        self.sample = None;
        self.received_fps = None;
        self.preview_fps = None;
        self.last_wait.set(None);
        self.max_ipc_gap = None;
        self.preview_intervals = FrameIntervals::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_pixels_and_rotates_from_the_original() {
        let data = RgbaImage::from_fn(3, 2, |x, y| Rgba([1 + (x + 3 * y) as u8, 11, 17, 255]));
        let address = data.as_ptr();
        let frame = Picture::new(data, Instant::now());
        assert_eq!(frame.image(0).as_bytes(0).unwrap().as_ptr(), address);
        for (turns, first_channel) in [
            (1, [4, 1, 5, 2, 6, 3]),
            (2, [6, 5, 4, 3, 2, 1]),
            (3, [3, 6, 2, 5, 1, 4]),
            (0, [1, 2, 3, 4, 5, 6]),
        ] {
            let image = frame.image(turns);
            let size = image.size(0);
            assert_eq!(
                (size.width.0 as u32, size.height.0 as u32),
                frame.dimensions(turns)
            );
            for (pixel, value) in image
                .as_bytes(0)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .zip(first_channel)
            {
                assert_eq!(pixel, [value, 11, 17, 255]);
            }
        }
    }

    #[test]
    fn quarter_turns_match_reference_even_at_strip_edges() {
        for (w, h) in [
            (1, 1),
            (1, 17),
            (7, 3),
            (8, 8),
            (9, 1),
            (17, 11),
            (73, 128),
            (128, 73),
        ] {
            let source = RgbaImage::from_fn(w, h, |x, y| {
                Rgba([x as u8, y as u8, (x * y) as u8, (x + y) as u8])
            });
            let frame = Picture::new(source.clone(), Instant::now());
            for (turns, expected) in [
                (1, imageops::rotate90(&source)),
                (3, imageops::rotate270(&source)),
            ] {
                let actual = frame.image(turns);
                assert_eq!(
                    actual.as_bytes(0).unwrap(),
                    expected.as_raw(),
                    "{w}x{h}, turns={turns}"
                );
            }
        }
    }

    #[test]
    fn max_preview_interval_needs_two_pictures_and_ignores_redraws() {
        let mut stats = Metrics::default();
        let first = Instant::now();
        for (offset, expected) in [
            (0, None),
            (40, Some(40)),
            (515, Some(475)),
            (550, Some(475)),
        ] {
            let now = first + Duration::from_millis(offset);
            let frame = Picture::new(RgbaImage::new(2, 2), now);
            stats.received(now);
            stats.submit(&frame, now);
            stats.submit(&frame, now + Duration::from_millis(15));
            assert_eq!(
                stats.preview_intervals.longest.get(),
                expected.map(Duration::from_millis)
            );
        }
        stats.stop();
        assert_eq!(stats.preview_intervals.longest.get(), None);
    }

    #[test]
    fn rates_count_distinct_frames_and_exclude_redraws() {
        let mut stats = Metrics::default();
        let start = Instant::now();
        assert_eq!(stats.received_fps, None);
        stats.received(start);
        stats.skipped = 2;
        stats.received(start);
        let frame = Picture::new(RgbaImage::new(1, 2), start);
        stats.submit(&frame, start + Duration::from_millis(15));
        stats.submit(&frame, start + Duration::from_millis(65));
        assert!(stats.sample(start + Duration::from_secs(1)));
        assert_eq!(stats.received_fps, Some(4.0));
        assert_eq!(stats.preview_fps, Some(1.0));
        assert_eq!(stats.preview_skipped, 1);
        assert_eq!(stats.last_wait.get(), Some(Duration::from_millis(15)));
        assert!(stats.sample(start + Duration::from_secs(2)));
        assert_eq!(stats.preview_fps, Some(0.0));
        stats.stop();
        assert_eq!(stats.preview_fps, None);
        assert!(stats.last_wait.get().is_none());
    }
}
