//! The app's utilities (its guide to plugins): unpacking and decoding done by the app, many times
//! faster than this module's own code runs in it. Built for anything else (its tests), the plugin
//! does the same itself.

#[link(wasm_import_module = "craft@1")]
unsafe extern "C" {
    #[link_name = "inflate"]
    fn app_inflate(from: i32, len: i32, kind: i32) -> i32;
    #[link_name = "decode_image"]
    fn app_decode_image(from: i32, len: i32) -> i64;
    fn read_answer(to: i32) -> i32;
}

/// What the app made, `len` bytes, read into the plugin's memory (a picture of 8192 × 8192 at most).
fn answer(len: usize) -> Option<Vec<u8>> {
    if len > 256 << 20 {
        return None;
    }
    let mut out = vec![0_u8; len];
    (unsafe { read_answer(out.as_mut_ptr() as i32) } == 1).then_some(out)
}

/// `bytes` unpacked, raw DEFLATE.
pub fn inflate(bytes: &[u8]) -> Option<Vec<u8>> {
    let len = unsafe { app_inflate(bytes.as_ptr() as i32, bytes.len() as i32, 0) };
    answer(usize::try_from(len).ok()?)
}

/// A PNG, JPEG, WebP, GIF or BMP decoded: its width, height and RGBA pixels.
pub fn decode_image(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let size = unsafe { app_decode_image(bytes.as_ptr() as i32, bytes.len() as i32) } as u64;
    let (w, h) = ((size & 0xffff_ffff) as usize, (size >> 32) as usize);
    if w == 0 || h == 0 {
        return None;
    }
    Some((w, h, answer(w.checked_mul(h)?.checked_mul(4)?)?))
}
