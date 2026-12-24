//! Bytes as base64 text (the standard alphabet, padded), for keeping binary data in text files.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` as base64.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [0, 1, 2].map(|i| chunk.get(i).copied().unwrap_or(0));
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for k in 0..4 {
            let c = if k <= chunk.len() { ALPHABET.get(((n >> (18 - 6 * k)) & 63) as usize).copied() } else { None };
            out.push(char::from(c.unwrap_or(b'=')));
        }
    }
    out
}

/// Each byte's place in [`ALPHABET`], or 64 for one that isn't in it (a picture's base64 can run
/// to tens of megabytes, too many to look each up in turn).
const PLACES: [u8; 256] = {
    let mut places = [64u8; 256];
    let mut i = 0;
    while i < 64 {
        #[allow(clippy::indexing_slicing)] // const evaluation: i is below 64, a byte below 256
        {
            places[ALPHABET[i] as usize] = i as u8;
        }
        i += 1;
    }
    places
};

/// The bytes in base64 `text` (spaces at either end ignored); none if it isn't base64.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let (quads, rest) = text.trim().as_bytes().as_chunks::<4>();
    // four letters of the alphabet at a time, three bytes each, up to the first quad that isn't
    // (padding, or a letter not of the alphabet): an undo history's tens of megabytes of text read
    // a letter at a time held the artwork's opening up (#564)
    let mut out = vec![0u8; quads.len() * 3];
    let mut whole = 0;
    for (quad, to) in quads.iter().zip(out.as_chunks_mut::<3>().0) {
        let [a, b, c, d] = quad.map(place);
        if (a | b | c | d) >= 64 {
            break;
        }
        let n = (u32::from(a) << 18) | (u32::from(b) << 12) | (u32::from(c) << 6) | u32::from(d);
        *to = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        whole += 1;
    }
    out.truncate(whole * 3);
    // the rest a letter at a time
    for quad in quads.get(whole..).unwrap_or_default() {
        decode_quad(quad, &mut out)?;
    }
    if !rest.is_empty() {
        decode_quad(rest, &mut out)?;
    }
    Some(out)
}

/// Byte `c`'s place in [`ALPHABET`], 64 or more for one that isn't in it.
fn place(c: u8) -> u8 {
    PLACES.get(usize::from(c)).copied().unwrap_or(64)
}

/// Up to four letters of base64 `quad` (one padded, or the text's last few) into `out`, as many
/// bytes as they make, up to padding; none if one isn't base64.
fn decode_quad(quad: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let mut n = 0u32;
    let mut real = 0;
    for (k, &c) in quad.iter().enumerate() {
        if c == b'=' {
            break;
        }
        let place = Some(place(c)).filter(|p| *p < 64)?;
        n |= u32::from(place) << (18 - 6 * k);
        real += 1;
    }
    out.extend([(n >> 16) as u8, (n >> 8) as u8, n as u8].into_iter().take(real.max(1) - 1));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_go_both_ways() {
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar", &[0, 255, 128, 7]] {
            assert_eq!(decode(&encode(bytes)).unwrap(), bytes);
        }
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode(b"fo"), "Zm8=");
        assert!(decode("no!").is_none());
    }

    /// The decoder as it read a letter at a time, to hold the quicker one to.
    fn decode_letter_by_letter(text: &str) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(text.len() / 4 * 3);
        for quad in text.trim().as_bytes().chunks(4) {
            let mut n = 0u32;
            let mut real = 0;
            for (k, &c) in quad.iter().enumerate() {
                if c == b'=' {
                    break;
                }
                let place = PLACES.get(usize::from(c)).copied().filter(|p| *p < 64)?;
                n |= u32::from(place) << (18 - 6 * k);
                real += 1;
            }
            out.extend([(n >> 16) as u8, (n >> 8) as u8, n as u8].into_iter().take(real.max(1) - 1));
        }
        Some(out)
    }

    /// Whatever the text, the bytes come out as a letter at a time made them: padded or not,
    /// padding part way, a last quad cut short, spaces at the ends, letters not of the alphabet.
    #[test]
    fn three_bytes_at_once_read_as_a_letter_at_a_time() {
        let mut texts: Vec<String> =
            (0..300usize).map(|n| encode(&(0..n).map(|i| (i * 37 + n) as u8).collect::<Vec<u8>>())).collect();
        texts.extend(
            [
                "QQ==QUJD",
                "QUJD QUJD",
                "  Zm9v  ",
                "Zm9",
                "Zm",
                "Z",
                "=",
                "====",
                "Zm9v!A==",
                "Zm\n9v",
                "Zm=v",
                "",
                "QQ",
            ]
            .map(str::to_owned),
        );
        for text in &texts {
            assert_eq!(decode(text), decode_letter_by_letter(text), "{text:?}");
        }
    }

    /// 16 MB of text read in at least twice as fast as a letter at a time, the fastest of three
    /// rounds each. Run in release for the numbers that matter:
    /// `cargo test -p procraft-engine --release base64::tests::decoding_megabytes -- --nocapture`
    #[test]
    fn decoding_megabytes_is_twice_as_quick_as_a_letter_at_a_time() {
        let bytes: Vec<u8> = (0..16usize << 20).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let text = encode(&bytes);
        // in turns, each one's best: whatever else the computer is at slows both
        let timed = |f: &dyn Fn() -> Option<Vec<u8>>| {
            let t = std::time::Instant::now();
            let read = f();
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(read.as_deref(), Some(&bytes[..]));
            ms
        };
        let (mut quick, mut slow) = (f64::INFINITY, f64::INFINITY);
        for _ in 0..12 {
            quick = quick.min(timed(&|| decode(&text)));
            slow = slow.min(timed(&|| decode_letter_by_letter(&text)));
        }
        println!("16 MB of base64 read in {quick:.1} ms, a letter at a time {slow:.1} ms");
        assert!(quick * 2.0 <= slow, "{quick:.1} ms against {slow:.1} ms a letter at a time");
    }
}
