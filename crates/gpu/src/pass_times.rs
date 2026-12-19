//! The GPU's own time at each kind of work a canvas's renders record (its passes), from timestamps
//! the GPU writes between them: for the log's line of a stroke, which says where the GPU's time a
//! frame went (#554: a big watercolour dual brush's frames came ~150 ms apart on a tablet whose
//! frames took ~15 ms on the processor, and nothing said which of the GPU's passes took the rest).
//!
//! Only on a device that writes timestamps between the commands of an encoder (Vulkan, Direct3D
//! 12, Metal, a computer's OpenGL; not OpenGL ES): there a timestamp costs the GPU next to nothing
//! and the times are read back a frame or so later, never waited for. Elsewhere nothing is timed.
//! Each mark says the kind of the work recorded after it, up to the next; a render's encoder is
//! closed (its last timestamp written and the lot resolved into a buffer read back) as it is sent.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// The kinds of work timed apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// All the rest: clears, commits, the history's copies, caches...
    Other,
    /// Stamps drawn over (or keeping the strongest), a stroke's tip among them.
    Stamps,
    /// Paint laid in place (wet paint, smudging) and put together with a dual brush's second.
    InPlace,
    /// A stroke's own stamps laid by its rule pixel by pixel (compute passes).
    Rule,
    /// A dual brush's second's stamps laid so.
    RuleSecond,
    /// What the rule's passes wrote copied into the stroke's textures.
    RuleCopy,
    /// Stamps laid by their rule in fragment passes (a GPU without compute passes).
    Fragments,
    /// A dual brush's second's marks (see `second_marks.rs`).
    SecondMarks,
    /// The layers and the stroke composited where they changed.
    Composite,
    /// The canvas drawn to the screen (with the glass and the zoomed-out copies).
    Display,
}

/// How many kinds of work are timed.
pub const PASSES: usize = 10;

impl Pass {
    /// All of them, in the order [`PassTimesSaid`] holds them.
    pub const ALL: [Pass; PASSES] = [
        Pass::Other,
        Pass::Stamps,
        Pass::InPlace,
        Pass::Rule,
        Pass::RuleSecond,
        Pass::RuleCopy,
        Pass::Fragments,
        Pass::SecondMarks,
        Pass::Composite,
        Pass::Display,
    ];

    /// What the log calls it.
    pub fn name(self) -> &'static str {
        match self {
            Pass::Other => "other",
            Pass::Stamps => "stamps",
            Pass::InPlace => "paint in place",
            Pass::Rule => "the rule's passes",
            Pass::RuleSecond => "its second's",
            Pass::RuleCopy => "copying them in",
            Pass::Fragments => "the rule in fragments",
            Pass::SecondMarks => "the second's marks",
            Pass::Composite => "composite",
            Pass::Display => "display",
        }
    }

    fn at(self) -> usize {
        Pass::ALL.iter().position(|&p| p == self).unwrap_or(0)
    }
}

/// The timestamps an encoder holds at most (one more closes it): marks past them count for the
/// kind before.
const MOST_MARKS: u32 = 511;

/// The buffers read back at once at most: an encoder closed while all are waiting goes untimed.
const MOST_READS: usize = 64;

/// The most GPU memory a canvas's buffers read back take (made as they are first needed): for tests
/// that count what a canvas holds.
#[doc(hidden)]
pub const PASS_TIMES_BYTES: u64 = MOST_READS as u64 * READ_BYTES;

/// The bytes of one: every timestamp an encoder holds.
const READ_BYTES: u64 = (MOST_MARKS as u64 + 1) * wgpu::QUERY_SIZE as u64;

/// What a read-back buffer is at.
const FREE: u8 = 0;
const WAITING: u8 = 1;
const MAPPED: u8 = 2;
const FAILED: u8 = 3;

struct Read {
    buffer: wgpu::Buffer,
    kinds: Vec<Pass>,
    state: Arc<AtomicU8>,
}

/// What a canvas's renders' passes took on the GPU since last taken, with the frames shown in that
/// while: see [`crate::Canvas::take_pass_times`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PassTimesSaid {
    /// Milliseconds at each kind of work, in [`Pass::ALL`]'s order.
    pub ms: [f64; PASSES],
    /// The submissions timed, and those that couldn't be (all read-back buffers waiting).
    pub timed: u64,
    pub untimed: u64,
    /// The renders that showed the canvas.
    pub frames: u64,
    /// The pixels the rule's passes went through, and the pixels of the stamps listed over them
    /// (each stamp listed over a tile, for each of its pixels): see the canvas's `rule_passed`.
    pub rule_pixels: u64,
    pub rule_listed: u64,
    /// The pixels composited.
    pub composited: u64,
}

impl PassTimesSaid {
    /// The milliseconds at `pass`.
    pub fn of(&self, pass: Pass) -> f64 {
        self.ms.get(pass.at()).copied().unwrap_or(0.0)
    }

    /// All the milliseconds timed.
    pub fn total(&self) -> f64 {
        self.ms.iter().sum()
    }

    /// The line the log says it in (per frame shown, where frames were shown).
    pub fn said(&self) -> String {
        let per = self.frames.max(1) as f64;
        let each = if self.frames > 0 { "a frame" } else { "in all" };
        let mut parts: Vec<(Pass, f64)> = Pass::ALL.iter().map(|&p| (p, self.of(p) / per)).collect();
        parts.retain(|(p, ms)| *ms >= 0.05 || (*p == Pass::Rule && self.of(Pass::RuleSecond) > 0.0));
        let ms = |v: f64| if v >= 10.0 { format!("{v:.0}") } else { format!("{v:.1}") };
        let list: Vec<String> = parts.iter().map(|(p, v)| format!("{} {}", p.name(), ms(*v))).collect();
        let mut line = format!(
            "{} ms {each} ({}): {}",
            ms(self.total() / per),
            match self.frames {
                0 => format!("{} submissions timed", self.timed),
                f => format!("{} submissions timed over {f} frames shown", self.timed),
            },
            if list.is_empty() { "nothing timed".to_owned() } else { list.join(", ") }
        );
        if self.untimed > 0 {
            line.push_str(&format!("; {} not timed", self.untimed));
        }
        if self.rule_pixels > 0 {
            let m = |v: u64| format!("{:.1}M", v as f64 / per / 1e6);
            line.push_str(&format!(
                "; {} px {each} through the rule, its stamps listed over {} px",
                m(self.rule_pixels),
                m(self.rule_listed)
            ));
        }
        if self.composited > 0 {
            line.push_str(&format!("; {:.1}M px {each} composited", self.composited as f64 / per / 1e6));
        }
        line
    }
}

/// A canvas's timestamps: see the module's doc.
pub(crate) struct PassTimes {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    /// Nanoseconds a tick.
    period: f64,
    /// The kind of work after each timestamp written in the encoder being recorded.
    marks: Vec<Pass>,
    reads: Vec<Read>,
    said: PassTimesSaid,
}

impl PassTimes {
    /// Timestamps on `device`, where it writes them inside encoders (none elsewhere, or where
    /// `PROCRAFT_PASS_TIMES=off`).
    pub(crate) fn on(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<PassTimes> {
        let wanted = wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if !device.features().contains(wanted) || std::env::var_os("PROCRAFT_PASS_TIMES").is_some_and(|v| v == "off") {
            return None;
        }
        let period = f64::from(queue.get_timestamp_period());
        if !(period.is_finite() && period > 0.0) {
            return None;
        }
        let count = MOST_MARKS + 1;
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("pass times"),
            ty: wgpu::QueryType::Timestamp,
            count,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pass times resolved"),
            size: u64::from(count) * wgpu::QUERY_SIZE as u64,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        Some(PassTimes { set, resolve, period, marks: Vec::new(), reads: Vec::new(), said: PassTimesSaid::default() })
    }

    /// The work recorded into `encoder` from here on is of kind `pass` (up to the next mark).
    pub(crate) fn mark(&mut self, encoder: &mut wgpu::CommandEncoder, pass: Pass) {
        if self.marks.last() == Some(&pass) || self.marks.len() as u32 >= MOST_MARKS {
            return;
        }
        encoder.write_timestamp(&self.set, self.marks.len() as u32);
        self.marks.push(pass);
    }

    /// The kind of work marked last in the encoder being recorded.
    pub(crate) fn last(&self) -> Option<Pass> {
        self.marks.last().copied()
    }

    /// `encoder` is about to be finished and sent: its last timestamp written and its times
    /// resolved into a buffer read back once it is done.
    pub(crate) fn close(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        if self.marks.is_empty() {
            return;
        }
        self.collect();
        let n = self.marks.len() as u32;
        encoder.write_timestamp(&self.set, n);
        let bytes = u64::from(n + 1) * wgpu::QUERY_SIZE as u64;
        let free = self.reads.iter().position(|r| r.state.load(Ordering::Acquire) == FREE);
        let at = match free {
            Some(at) => at,
            None if self.reads.len() < MOST_READS => {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("pass times read"),
                    size: READ_BYTES,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.reads.push(Read { buffer, kinds: Vec::new(), state: Arc::new(AtomicU8::new(FREE)) });
                self.reads.len() - 1
            }
            None => {
                self.said.untimed = self.said.untimed.saturating_add(1);
                self.marks.clear();
                return;
            }
        };
        let Some(read) = self.reads.get_mut(at) else { return };
        encoder.resolve_query_set(&self.set, 0..n + 1, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &read.buffer, 0, bytes);
        read.kinds = std::mem::take(&mut self.marks);
        read.state.store(WAITING, Ordering::Release);
        let state = Arc::clone(&read.state);
        encoder.map_buffer_on_submit(&read.buffer, wgpu::MapMode::Read, 0..bytes, move |r| {
            state.store(if r.is_ok() { MAPPED } else { FAILED }, Ordering::Release);
        });
    }

    /// Takes in the times read back so far.
    pub(crate) fn collect(&mut self) {
        for read in &mut self.reads {
            match read.state.load(Ordering::Acquire) {
                MAPPED => {
                    let n = read.kinds.len() + 1;
                    let bytes = n as u64 * wgpu::QUERY_SIZE as u64;
                    if let Ok(view) = read.buffer.get_mapped_range(0..bytes) {
                        let ticks: Vec<u64> = view.as_chunks::<8>().0.iter().map(|b| u64::from_le_bytes(*b)).collect();
                        for (k, pass) in read.kinds.iter().enumerate() {
                            let (Some(&a), Some(&b)) = (ticks.get(k), ticks.get(k + 1)) else { continue };
                            // (a GPU that reorders the work between two may write them out of order)
                            let ns = b.saturating_sub(a) as f64 * self.period;
                            if let Some(ms) = self.said.ms.get_mut(pass.at()) {
                                *ms += ns / 1e6;
                            }
                        }
                        self.said.timed = self.said.timed.saturating_add(1);
                    }
                    read.buffer.unmap();
                    read.state.store(FREE, Ordering::Release);
                }
                FAILED => {
                    self.said.untimed = self.said.untimed.saturating_add(1);
                    read.state.store(FREE, Ordering::Release);
                }
                _ => {}
            }
        }
    }

    /// What was timed since last taken (frames and pixels are the canvas's to fill in).
    pub(crate) fn take(&mut self) -> PassTimesSaid {
        self.collect();
        std::mem::take(&mut self.said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line says each kind's time a frame, the rule's second named even when it alone took
    /// time, and the pixels.
    #[test]
    fn the_line_says_each_pass_a_frame() {
        let mut said = PassTimesSaid { frames: 10, timed: 20, ..PassTimesSaid::default() };
        said.ms[Pass::Rule.at()] = 400.0;
        said.ms[Pass::RuleSecond.at()] = 600.0;
        said.ms[Pass::Composite.at()] = 31.0;
        said.ms[Pass::Display.at()] = 0.1;
        said.rule_pixels = 30_000_000;
        said.rule_listed = 2_000_000_000;
        said.composited = 25_000_000;
        assert_eq!(
            said.said(),
            "103 ms a frame (20 submissions timed over 10 frames shown): the rule's passes 40, its second's 60, \
             composite 3.1; 3.0M px a frame through the rule, its stamps listed over 200.0M px; 2.5M px a frame \
             composited"
        );
        assert_eq!(PassTimesSaid::default().said(), "0.0 ms in all (0 submissions timed): nothing timed");
    }
}
