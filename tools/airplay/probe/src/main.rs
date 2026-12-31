use session::{Session, State};
use std::time::Instant;

type Sink = unsafe extern "C" fn(*mut std::ffi::c_void, u64, i32, *const u8, i32, u64);

unsafe extern "C" {
    fn simulate(sink: Sink, receiver: *mut std::ffi::c_void, generation: u64, stop: bool);
}

#[derive(Default)]
struct Receiver {
    session: Session,
    packets: Vec<(i32, u64, Vec<u8>)>,
}

unsafe extern "C" fn receive(
    receiver: *mut std::ffi::c_void,
    id: u64,
    kind: i32,
    data: *const u8,
    len: i32,
    time: u64,
) {
    // SAFETY: simulate borrows the receiver exclusively and calls back synchronously.
    let rx = unsafe { &mut *receiver.cast::<Receiver>() };
    if kind == -1 {
        rx.session.disconnected(id);
        if rx.session.state() == State::Idle {
            rx.packets.clear();
        }
        return;
    }
    if !rx.session.accepts_media(id)
        || data.is_null()
        || !(1..=4096).contains(&len)
        || rx.packets.len() >= 8
    {
        return;
    }
    // SAFETY: The fixture guarantees the indicated extent for accepted lengths.
    // Copy before returning because UxPlay owns its callback buffers.
    let bytes = unsafe { std::slice::from_raw_parts(data, len as usize) };
    rx.packets.push((kind, time, bytes.to_vec()));
}

impl Receiver {
    fn emit(&mut self, id: u64, stop: bool) {
        // SAFETY: The bridge stores neither the context nor the callback beyond this call.
        unsafe { simulate(receive, std::ptr::from_mut(self).cast(), id, stop) }
    }
}

fn main() {
    let mut rx = Receiver::default();
    let now = Instant::now();
    let first = rx.session.request(now).unwrap();
    rx.emit(first, false);
    assert!(rx.packets.is_empty());
    rx.session.approve(now);
    rx.emit(first, false);
    let expected = [
        (0, 1_000_000_000, vec![1, 2, 3]),
        (8, 1_010_000_000, vec![1, 2, 3]),
    ];
    assert_eq!(rx.packets, expected);
    rx.emit(first, true);
    assert!(rx.packets.is_empty());
    let second = rx.session.request(now).unwrap();
    rx.session.approve(now);
    rx.emit(first, false);
    rx.emit(second, false);
    rx.emit(first, true);
    assert_eq!(rx.packets, expected);
    assert!(rx.session.accepts_media(second));
    rx.emit(second, true);
    assert!(rx.packets.is_empty());
    println!(
        "PASS: UxPlay callback ABI, approval, timestamps, invalid input, reconnect, disconnect"
    );
}
