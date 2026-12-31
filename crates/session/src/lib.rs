use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum State {
    #[default]
    Idle,
    Pending(Instant),
    Streaming(Instant),
    Expired,
}

#[derive(Default)]
pub struct Session {
    generation: u64,
    state: State,
    format: usize,
}

pub const FORMATS: [(u32, u32); 3] = [(1280, 720), (720, 1280), (1024, 768)];

impl Session {
    pub fn state(&self) -> State {
        self.state
    }

    pub fn accepts_media(&self, id: u64) -> bool {
        id == self.generation && matches!(self.state, State::Streaming(_))
    }

    pub fn disconnected(&mut self, id: u64) {
        if id == self.generation {
            self.stop();
        }
    }

    pub fn request(&mut self, now: Instant) -> Option<u64> {
        if !matches!(self.state, State::Idle | State::Expired) {
            return None;
        }
        self.generation += 1;
        self.state = State::Pending(now + TIMEOUT);
        Some(self.generation)
    }

    pub fn expire(&mut self, id: u64, now: Instant) {
        if id == self.generation && matches!(self.state, State::Pending(end) if now >= end) {
            self.state = State::Expired;
        }
    }

    pub fn approve(&mut self, now: Instant) {
        self.expire(self.generation, now);
        if matches!(self.state, State::Pending(_)) {
            self.state = State::Streaming(now);
        }
    }

    pub fn stop(&mut self) {
        self.state = State::Idle;
    }

    pub fn dimensions(&self) -> (u32, u32) {
        FORMATS[self.format]
    }

    pub fn next_format(&mut self) {
        self.format = (self.format + 1) % FORMATS.len();
    }

    pub fn frame(&self, now: Instant) -> Option<(u32, u32, f32)> {
        let State::Streaming(start) = self.state else {
            return None;
        };
        let (w, h) = self.dimensions();
        Some((w, h, (now.duration_since(start).as_secs_f32() / 3.).fract()))
    }
}

pub fn fit(w: f32, h: f32, src_w: u32, src_h: u32) -> (f32, f32) {
    let scale = (w / src_w as f32).min(h / src_h as f32);
    (src_w as f32 * scale, src_h as f32 * scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_and_disconnect_gate_every_frame() {
        let mut s = Session::default();
        let t = Instant::now();
        s.request(t).unwrap();
        assert!(s.frame(t).is_none());
        assert!(s.request(t).is_none());
        s.stop();
        s.approve(t);
        assert!(s.frame(t).is_none());
        s.request(t).unwrap();
        s.approve(t);
        assert!(s.request(t).is_none());
        assert_eq!(s.frame(t), Some((1280, 720, 0.)));
        s.next_format();
        assert_eq!(s.frame(t), Some((720, 1280, 0.)));
        s.stop();
        assert!(s.frame(t).is_none());
    }
    #[test]
    fn late_timer_cannot_expire_next_request() {
        let mut s = Session::default();
        let t = Instant::now();
        let old = s.request(t).unwrap();
        s.stop();
        s.request(t).unwrap();
        s.expire(old, t + TIMEOUT);
        assert!(matches!(s.state, State::Pending(_)));
        s.approve(t + TIMEOUT);
        assert_eq!(s.state, State::Expired);
        assert!(s.frame(t + TIMEOUT).is_none());
    }
    #[test]
    fn old_media_and_disconnect_do_not_cross_sessions() {
        let mut s = Session::default();
        let t = Instant::now();
        let old = s.request(t).unwrap();
        assert!(!s.accepts_media(old));
        s.approve(t);
        assert!(s.accepts_media(old));
        s.disconnected(old);
        assert!(!s.accepts_media(old));
        let current = s.request(t).unwrap();
        s.approve(t);
        s.disconnected(old);
        assert!(!s.accepts_media(old));
        assert!(s.accepts_media(current));
    }

    #[test]
    fn letterbox() {
        assert_eq!(fit(800., 600., 1280, 720), (800., 450.));
        assert_eq!(fit(800., 640., 720, 1280), (360., 640.));
        assert_eq!(fit(800., 600., 1024, 768), (800., 600.));
    }
}
