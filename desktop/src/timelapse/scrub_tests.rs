//! What dragging across the time-lapse replay shows (issue #638).
use super::*;

/// A folder of its own under the temp folder, gone with the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("procraft-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Frame `i` of a painting under way: dabs laid one after another over a paper with a grain.
fn painted(canvas: &mut [u8], w: u32, h: u32, i: u32) {
    if i == 0 {
        for (n, p) in canvas.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let g = 225 + ((n as u32).wrapping_mul(2_654_435_761) >> 28) as u8;
            *p = [g, g, g - 8, 255];
        }
    }
    for d in 0..6u32 {
        let r = (i * 6 + d).wrapping_mul(2_654_435_761);
        let (cx, cy, radius) = ((r >> 7) % w, (r >> 17) % h, h / 20 + (r >> 3) % (h / 14).max(1));
        let colour = [(r >> 24) as u8, (r >> 12) as u8, (r >> 5) as u8, 255];
        for y in cy.saturating_sub(radius)..(cy + radius).min(h) {
            for x in cx.saturating_sub(radius)..(cx + radius).min(w) {
                if (x.abs_diff(cx)).pow(2) + (y.abs_diff(cy)).pow(2) < radius * radius {
                    let at = ((y * w + x) * 4) as usize;
                    canvas[at..at + 4].copy_from_slice(&colour);
                }
            }
        }
    }
}

/// A frame that says its number: eight bars, light where that bit of `i` is set.
pub fn numbered(i: u32, w: u32, h: u32) -> Vec<u8> {
    (0..w * h)
        .flat_map(|n| if i >> (n % w * 8 / w) & 1 == 1 { [225, 225, 225, 255] } else { [30, 30, 30, 255] })
        .collect()
}

/// The number a frame made by [`numbered`] says, from RGBA rows.
pub fn number_of(rgba: &[u8], w: u32, h: u32) -> u32 {
    let light = |bar: u32| rgba[((h / 2 * w + (bar * 2 + 1) * w / 16) * 4) as usize] > 128;
    (0..8).filter(|&bar| light(bar)).map(|bar| 1 << bar).sum()
}

/// A time-lapse of `clips` videos of `each` frames in `dir`, `frame(i)` its frames, `w` x `h`; none
/// where no video can be made here.
fn kept_as_videos(
    dir: &std::path::Path,
    (clips, each): (u32, u32),
    (w, h): (u32, u32),
    hevc: bool,
    mut frame: impl FnMut(u32) -> Vec<u8>,
) -> Option<Arc<TimeLapse>> {
    let lapse = TimeLapse::new(dir.to_string_lossy().into_owned());
    lapse.set_settings(procraft_core::TimeLapseSettings { hevc, ..lapse.settings() });
    for i in 0..clips * each {
        assert!(lapse.record(frame(i), w, h), "frame {i} recorded");
        if (i + 1) % each == 0 {
            into_videos(&lapse, &|| true);
        }
    }
    (lapse.clips().len() == clips as usize).then_some(lapse)
}

/// The sizes tried: the first's videos are made by the processor's encoder on Windows, the
/// second's by a GPU's where there is one.
const SIZES: [(u32, u32); 2] = [(240, 192), (320, 256)];

/// A replay of two videos of 90 numbered frames each; none where no video can be made here. If
/// `sparse`, videos made before (or elsewhere) whose key frames are as far apart as their encoder
/// likes: these have one alone, or two.
fn numbered_replay((w, h): (u32, u32), sparse: bool) -> Option<(Folder, Arc<TimeLapse>, Replay)> {
    static MADE: AtomicUsize = AtomicUsize::new(0);
    let dir = Folder::new(&format!("scrub-{}", MADE.fetch_add(1, Ordering::Relaxed)));
    let lapse = kept_as_videos(&dir.0, (2, 90), (w, h), false, |i| numbered(i, w, h))?;
    for clip in lapse.clips().iter().filter(|_| sparse) {
        let path = std::path::Path::new(&clip.path);
        let made = crate::video::write_mp4(path, w, h, w, 30.0, false, 4, None, 90, |i, w, h| {
            Some(numbered(clip.first + i as u32, w, h))
        });
        assert_eq!(made, Ok((w, h)));
    }
    let replay = Replay::new(lapse.count());
    Some((dir, lapse, replay))
}

fn shown(r: &Replay) -> Option<u32> {
    r.shown.as_ref().map(|(i, _)| *i)
}

/// How many frames the drag under way has read.
fn read(r: &Replay) -> u32 {
    r.drag.as_ref().map_or(0, |d| d.0.state().read)
}

/// The replay dragged to `to` and held there until that frame shows; it is the right picture.
fn held(r: &mut Replay, ctx: &egui::Context, lapse: &Arc<TimeLapse>, to: u32) {
    (r.scrub, r.index) = (Some((0.0, 0)), to);
    let began = Instant::now();
    while shown(r) != Some(to) && began.elapsed() < Duration::from_secs(60) {
        r.fetch(ctx, lapse);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(shown(r), Some(to));
    let st = r.drag.as_ref().unwrap().0.state();
    let picture = &st.kept.iter().find(|(i, _)| *i == to).unwrap().1;
    let rgba: Vec<u8> = picture.pixels.iter().flat_map(|p| p.to_array()).collect();
    let [w, h] = picture.size;
    assert_eq!(number_of(&rgba, w as u32, h as u32), to, "the picture of another frame");
}

/// Issue #638: dragged anywhere in the videos, on, back and from one to the other, the replay shows
/// the frame there after reading from the key frame before it: a second of frames at most in the
/// videos made now, whichever encoder makes them, and never more than one video's in those that
/// have a key frame at their start alone. Dragged back frame by frame it reads on average a few
/// for each, not all those before it each time.
#[test]
fn a_drag_shows_each_frame_it_is_held_at_after_reading_few() {
    for (size, sparse) in SIZES.into_iter().flat_map(|size| [(size, false), (size, true)]) {
        let Some((_dir, lapse, mut replay)) = numbered_replay(size, sparse) else {
            return eprintln!("skipped: no videos can be made here");
        };
        let ctx = egui::Context::default();
        let (most, most_back) = if sparse { (90, 90 * 6) } else { (31, 150) };
        for to in [5, 85, 100, 40, 179, 89, 90, 0, 149] {
            let before = read(&replay);
            held(&mut replay, &ctx, &lapse, to);
            let read = read(&replay) - before;
            assert!(read <= most, "{size:?}, sparse {sparse}: {read} frames read for frame {to}");
        }
        replay.drag = None;
        for to in (100..=170).rev() {
            held(&mut replay, &ctx, &lapse, to);
        }
        let read = read(&replay);
        assert!(read <= most_back, "{size:?}, sparse {sparse}: {read} frames read for 71 dragged back over");
        // let go, it reads on from there
        let stop = Arc::new(AtomicBool::new(false));
        let on: Vec<(u32, u32)> = read_in_order(Arc::clone(&lapse), (168..175).collect(), stop)
            .iter()
            .map(|(i, f)| (i, number_of(&f.rgba, f.width, f.height)))
            .collect();
        assert_eq!(on, (168..175).map(|i| (i, i)).collect::<Vec<_>>());
    }
}

/// Issue #638: dragged on and on, the place wanted moving with every frame read, new pictures keep
/// showing. (A reader begun again at each move never reached one.)
#[test]
fn a_drag_that_never_rests_keeps_showing_new_pictures() {
    for (size, sparse) in SIZES.into_iter().flat_map(|size| [(size, false), (size, true)]) {
        let Some((_dir, lapse, mut replay)) = numbered_replay(size, sparse) else {
            return eprintln!("skipped: no videos can be made here");
        };
        let ctx = egui::Context::default();
        held(&mut replay, &ctx, &lapse, 179);
        // (what that kept gone, so what shows is read while moving)
        replay.drag = None;
        let (mut news, mut before) = (0, shown(&replay));
        let began = Instant::now();
        let mut read_then = 0;
        while replay.index > 10 && began.elapsed() < Duration::from_secs(60) {
            // on with every frame read, and where it has the one wanted
            if read(&replay) != read_then || shown(&replay) == Some(replay.index) {
                read_then = read(&replay);
                replay.index = replay.index.saturating_sub(1).max(10);
            }
            replay.fetch(&ctx, &lapse);
            if shown(&replay) != before {
                before = shown(&replay);
                news += 1;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        let read = read(&replay);
        let at = replay.index;
        eprintln!("NUM {size:?}, sparse {sparse}: {news} pictures for {read} frames read");
        assert!(at == 10 && news >= 30, "{size:?}, sparse {sparse}: {news} pictures for {read} frames read, at {at}");
    }
}

/// What a drag keeps stays within its bound, those nearest the place wanted.
#[test]
fn a_drag_keeps_the_pictures_nearest_within_its_bound() {
    let dragged = Dragged::default();
    dragged.state().want = 30;
    let (w, h) = (1280, 960);
    let frame = ThumbnailImage { width: w, height: h, rgba: vec![255; (w * h * 4) as usize] };
    for i in 0..80 {
        dragged.keep(i, &frame);
    }
    let st = dragged.state();
    let bytes: usize = st.kept.iter().map(|(_, p)| p.pixels.len() * 4).sum();
    assert!(bytes <= DRAG_KEEPS, "{bytes}");
    assert!(st.kept.len() >= 30, "{} kept", st.kept.len());
    assert!(st.kept.iter().all(|(i, _)| i.abs_diff(30) <= 17), "far ones kept");
}

/// What a drag showed: a line of numbers for it, against the clock.
#[test]
#[ignore = "numbers of this computer's, against the clock"]
fn a_drag_s_numbers() {
    let dir = Folder::new("scrub-numbers");
    let started = Instant::now();
    let how = std::env::var("PROCRAFT_SCRUB").unwrap_or_default();
    let (w, h) = (1280, 960);
    let mut canvas = vec![255u8; (w * h * 4) as usize];
    let mut frame = |i| {
        painted(&mut canvas, w, h, i);
        canvas.clone()
    };
    let lapse = if how == "pictures" {
        let lapse = TimeLapse::new(dir.0.to_string_lossy().into_owned());
        for i in 0..200 {
            assert!(lapse.record(frame(i), w, h));
        }
        lapse
    } else {
        kept_as_videos(&dir.0, (3, 300), (w, h), how == "hevc", frame).expect("videos made")
    };
    if how == "one key frame" {
        // as another app or system may make them
        for clip in lapse.clips() {
            let to = dir.0.join("again.mp4");
            let made = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-i", &clip.path, "-c:v", "libx264", "-g", "300", "-sc_threshold", "0"])
                .arg(&to)
                .status();
            assert!(made.unwrap().success());
            std::fs::rename(&to, &clip.path).unwrap();
        }
    }
    let count = lapse.count();
    eprintln!(
        "NUM {how}: {count} frames, {} videos, {} MB, made in {:?}",
        lapse.clips().len(),
        lapse.bytes() >> 20,
        started.elapsed()
    );
    let ctx = egui::Context::default();
    let mut replay = Replay::new(count);
    // (a window's frame: fetched and its textures taken)
    let frame = |r: &mut Replay| {
        r.fetch(&ctx, &lapse);
        std::thread::sleep(Duration::from_millis(15));
    };
    let began = Instant::now();
    while shown(&replay).is_none() && began.elapsed().as_secs() < 20 {
        frame(&mut replay);
    }
    eprintln!("NUM first picture after {:?}", began.elapsed());
    let last = count as f32 - 1.0;
    for (name, from, speed) in [
        ("slowly on", 0.45, 30.0f32),
        ("slowly back", 0.6, -30.0),
        ("on", 0.2, 120.0),
        ("back", 0.9, -120.0),
        ("fast on", 0.05, 400.0),
        ("fast back", 0.95, -400.0),
    ] {
        let from = from * last;
        replay.scrub = Some((0.0, from as u32));
        let (mut news, mut worst, mut off, mut looks) = (0, Duration::ZERO, 0u64, 0u64);
        let (began, mut changed, mut before) = (Instant::now(), Instant::now(), shown(&replay));
        while began.elapsed() < Duration::from_secs(2) {
            replay.index = (from + speed * began.elapsed().as_secs_f32()).clamp(0.0, last) as u32;
            frame(&mut replay);
            if shown(&replay) != before {
                before = shown(&replay);
                news += 1;
                changed = Instant::now();
            }
            worst = worst.max(changed.elapsed());
            off += u64::from(before.unwrap_or(0).abs_diff(replay.index));
            looks += 1;
        }
        let held = Instant::now();
        while shown(&replay) != Some(replay.index) && held.elapsed().as_secs() < 20 {
            frame(&mut replay);
        }
        eprintln!(
            "NUM {name:12} {:5.1} pictures a second, longest without {:4} ms, {:3} frames off on average, the one held after {:4} ms",
            f64::from(news) / 2.0,
            worst.as_millis(),
            off / looks.max(1),
            held.elapsed().as_millis()
        );
        replay.scrub = None;
    }
}
