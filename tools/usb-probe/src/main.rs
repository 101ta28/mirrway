unsafe extern "C" {
    fn classify_sample(data: *const u8, len: usize) -> i32;
}

fn classify(bytes: &[u8]) -> i32 {
    if bytes.len() > 4096 {
        return -1;
    }
    // SAFETY: The C++ probe reads the borrowed slice synchronously and retains no pointers.
    unsafe { classify_sample(bytes.as_ptr(), bytes.len()) }
}

fn main() {
    // Synthetic headers only. There is no device I/O or actual media payload.
    let mut header = *b"\x14\0\0\0nysa\0\0\0\0\0\0\0\0deef";
    assert_eq!(classify(&header), 1);
    header[16..].copy_from_slice(b"!tae");
    assert_eq!(classify(&header), 2);
    assert_eq!(classify(&header[..19]), -1);
    header[..4].fill(0xff);
    assert_eq!(classify(&header), -1);
    println!("PASS: video, audio, truncated and oversized QuickTime headers");
}
