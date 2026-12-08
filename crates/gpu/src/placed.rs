//! Copies between textures and buffers, made as Direct3D 12 without unrestricted copy pitches
//! makes them where a test asks (see [`Gpu::emulate_placed_copies`]), or as a driver that writes
//! a copy's rows whole (see [`Gpu::emulate_whole_row_copies`]).
//!
//! Direct3D 12 without them (on Windows 10, and with older drivers, as many integrated GPUs have)
//! places a texture's rows in a buffer only at offsets that are multiples of [`PLACEMENT`]. wgpu
//! copies from a texture to any other offset through a buffer of its own, holding whatever its
//! memory held, and copies that back whole: the rest of each row but the last with it, so what
//! else the buffer held between the copy's rows is written over. A copy from a buffer to such an
//! offset goes through a buffer of its own too, which holds just what it copies.
//!
//! wgpu's Direct3D 12 layer makes that buffer as it records the copy, and stops the app where
//! the GPU's memory is full (an old GPU's, with a heavy brush). So the canvas asks for every copy
//! at a placed offset on every backend: one from a buffer that starts elsewhere (a wet stroke's
//! window part) goes through a buffer the window keeps for them, made as the first wants it and let
//! go with the window (see [`Through`]). Any other is counted ([`Gpu::unplaced_copies_asked`]).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::Gpu;

/// The multiple of bytes a copy between a texture and a buffer is placed at in the buffer on
/// Direct3D 12 without unrestricted copy pitches (see the module's note).
pub(crate) const PLACEMENT: u64 = 512;

/// Whether a device's copies are made as placed (see [`Gpu::emulate_placed_copies`]), and how many
/// from a texture went through a buffer of their own.
#[derive(Default)]
pub(crate) struct Placed {
    on: AtomicBool,
    /// Copies from a texture whose rows leave room between them in the buffer are made as a
    /// driver that writes whole rows makes them (see [`Gpu::emulate_whole_row_copies`]).
    rows: AtomicBool,
    staged: AtomicU64,
    /// Copies asked for at an offset not placed (see [`unplaced`]), on any backend.
    unplaced: AtomicU64,
}

/// The buffer copies from a buffer at offsets not placed go through (see the module's note), kept
/// by what makes them (a wet stroke's window) and let go with it: made as the first wants it, and
/// made again bigger as one wants more. Kept by the device instead, one made as a library drew its
/// brushes' sample strokes stayed after all else they made was let go, and held on to a block of
/// the GPU's memory wgpu's allocator had made for them (64 MB).
#[derive(Default)]
pub(crate) struct Through(std::sync::Mutex<Option<wgpu::Buffer>>);

/// Whether a copy of `size` laid out as `layout` asks for a part of its buffer at an offset not a
/// multiple of [`PLACEMENT`]: its first image's, or (a copy of several layers, which is made a
/// layer at a time) a later one's.
fn unplaced(layout: wgpu::TexelCopyBufferLayout, size: wgpu::Extent3d) -> bool {
    let row = u64::from(layout.bytes_per_row.unwrap_or(0));
    let image = row * u64::from(layout.rows_per_image.unwrap_or(size.height));
    !layout.offset.is_multiple_of(PLACEMENT) || (size.depth_or_array_layers > 1 && !image.is_multiple_of(PLACEMENT))
}

/// Bytes a copy of `size` from or into a buffer laid out as `layout` spans in it, from its first
/// pixel to its last (pixels `block` bytes): what the buffer of its own takes.
fn spans(layout: wgpu::TexelCopyBufferLayout, size: wgpu::Extent3d, block: u32) -> u64 {
    let last = u64::from(size.width) * u64::from(block);
    let row = layout.bytes_per_row.map_or(last, u64::from);
    let rows = layout.rows_per_image.unwrap_or(size.height);
    let image = row * u64::from(size.height.saturating_sub(1)) + last;
    row * u64::from(rows) * u64::from(size.depth_or_array_layers.saturating_sub(1)) + image
}

impl Gpu {
    /// Copies between textures and buffers made from now on as Direct3D 12 without unrestricted
    /// copy pitches makes them (`on`), on this device and its clones (see the module's note): a
    /// copy from a texture to an offset it doesn't place goes through a buffer of its own holding
    /// every byte 255, and all of that is copied back. For tests on other GPUs.
    #[doc(hidden)]
    pub fn emulate_placed_copies(&self, on: bool) {
        self.placed.on.store(on, Ordering::Relaxed);
    }

    /// Copies from a texture into a buffer made from now on as a driver that writes a copy's rows
    /// whole makes them (`on`), on this device and its clones: one whose rows leave room between
    /// them in the buffer (a part of a wider picture's rows) goes through a buffer of its own
    /// holding every byte 255, all of which is copied back, so the rest of each of its rows but
    /// the last is written over, wherever it starts. For tests on other GPUs.
    #[doc(hidden)]
    pub fn emulate_whole_row_copies(&self, on: bool) {
        self.placed.rows.store(on, Ordering::Relaxed);
    }

    /// How many copies from a texture went through a buffer of their own, which writes over the
    /// rest of their rows but the last (see [`Gpu::emulate_placed_copies`]).
    #[doc(hidden)]
    pub fn placed_copies_staged(&self) -> u64 {
        self.placed.staged.load(Ordering::Relaxed)
    }

    /// How many copies between a texture and a buffer were asked for at an offset Direct3D 12
    /// without unrestricted copy pitches doesn't place (see the module's note), on any backend.
    #[doc(hidden)]
    pub fn unplaced_copies_asked(&self) -> u64 {
        self.placed.unplaced.load(Ordering::Relaxed)
    }

    /// Counts a copy asked for at an offset not placed (see [`unplaced`]), and tells the log the
    /// first one.
    fn asked(&self, layout: wgpu::TexelCopyBufferLayout, size: wgpu::Extent3d, way: &str) {
        if unplaced(layout, size) && self.placed.unplaced.fetch_add(1, Ordering::Relaxed) == 0 {
            log::warn!(
                "a copy {way} a buffer at {} ({:?} bytes a row, {:?}) isn't placed at a multiple of {PLACEMENT} bytes",
                layout.offset,
                layout.bytes_per_row,
                size
            );
        }
    }

    /// A buffer of at least `bytes` a copy from a buffer at an offset not placed goes through (see
    /// the module's note): the one `through` keeps (made, or made bigger, if it holds none that
    /// size), else one of its own. Made by the app, never as a copy is recorded: a GPU whose memory
    /// is full refuses it with an error, logged, rather than stopping the app.
    fn scratch(&self, through: Option<&Through>, bytes: u64) -> wgpu::Buffer {
        let made = |size: u64| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("placed copy"),
                size,
                usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let Some(through) = through else { return made(bytes) };
        let mut kept = through.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(buffer) = kept.as_ref().filter(|b| b.size() >= bytes) {
            return buffer.clone();
        }
        let most = self.device.limits().max_buffer_size;
        let buffer = made(bytes.next_power_of_two().max(1 << 16).min(most).max(bytes));
        *kept = Some(buffer.clone());
        buffer
    }

    /// Whether a copy with `layout` goes through a buffer of its own (see
    /// [`Gpu::emulate_placed_copies`]): one from or into a buffer at an offset not placed, a
    /// whole number of 4-byte words long (as a copy between buffers is).
    fn staged(&self, layout: wgpu::TexelCopyBufferLayout, bytes: u64) -> bool {
        self.placed.on.load(Ordering::Relaxed)
            && !layout.offset.is_multiple_of(PLACEMENT)
            && bytes.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
    }

    /// `encoder.copy_texture_to_buffer`, made as Direct3D 12 without unrestricted copy pitches
    /// makes it, or as a driver that writes a copy's rows whole, where a test asks (see
    /// [`Gpu::emulate_placed_copies`], [`Gpu::emulate_whole_row_copies`]).
    pub(crate) fn copy_texture_to_buffer(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        from: wgpu::TexelCopyTextureInfo<'_>,
        into: wgpu::TexelCopyBufferInfo<'_>,
        size: wgpu::Extent3d,
    ) {
        let layout = into.layout;
        self.asked(layout, size, "into");
        let block = from.texture.format().block_copy_size(Some(from.aspect)).unwrap_or(4);
        let bytes = spans(layout, size, block);
        // (rows with room between them, as a driver writing them whole writes over)
        let gaps = size.height > 1 && layout.bytes_per_row.is_some_and(|row| row > size.width * block);
        let whole_rows = self.placed.rows.load(Ordering::Relaxed) && gaps;
        if !whole_rows && !self.staged(layout, bytes) {
            encoder.copy_texture_to_buffer(from, into, size);
            return;
        }
        self.placed.staged.fetch_add(1, Ordering::Relaxed);
        let filler = vec![255; usize::try_from(bytes).unwrap_or(0)];
        let usage = wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        let staged = crate::canvas::buffer_init(&self.device, "placed copy", &filler, usage);
        let at_start = wgpu::TexelCopyBufferLayout { offset: 0, ..layout };
        encoder.copy_texture_to_buffer(from, wgpu::TexelCopyBufferInfo { buffer: &staged, layout: at_start }, size);
        encoder.copy_buffer_to_buffer(&staged, 0, into.buffer, layout.offset, bytes);
    }

    /// `encoder.copy_buffer_to_texture`, from a placed offset on every backend (one from a buffer
    /// at an offset not placed goes through a buffer of its own: see the module's note), and as the
    /// driver of a GPU whose new textures start stale makes it (see
    /// [`Gpu::emulate_stale_textures`]).
    pub(crate) fn copy_buffer_to_texture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        from: wgpu::TexelCopyBufferInfo<'_>,
        into: wgpu::TexelCopyTextureInfo<'_>,
        size: wgpu::Extent3d,
    ) {
        self.copy_buffer_to_texture_through(encoder, from, into, size, None);
    }

    /// [`Gpu::copy_buffer_to_texture`], a copy from a buffer at an offset not placed going through
    /// the buffer `through` keeps, where given (see [`Through`]).
    pub(crate) fn copy_buffer_to_texture_through(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        from: wgpu::TexelCopyBufferInfo<'_>,
        into: wgpu::TexelCopyTextureInfo<'_>,
        size: wgpu::Extent3d,
        through: Option<&Through>,
    ) {
        if let Some((stale, copied)) = self.stale_after_buffer_copy(&into, size) {
            self.copy_buffer_to_texture_placed(encoder, from, copied.as_image_copy(), size, through);
            self.copy_as_the_driver(encoder, &copied, into, size, &stale);
            return;
        }
        self.copy_buffer_to_texture_placed(encoder, from, into, size, through);
    }

    /// [`Gpu::copy_buffer_to_texture_through`] from a placed offset, whatever the texture held
    /// before.
    fn copy_buffer_to_texture_placed(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        from: wgpu::TexelCopyBufferInfo<'_>,
        into: wgpu::TexelCopyTextureInfo<'_>,
        size: wgpu::Extent3d,
        through: Option<&Through>,
    ) {
        let layout = from.layout;
        let block = into.texture.format().block_copy_size(Some(into.aspect)).unwrap_or(4);
        let bytes = spans(layout, size, block);
        let words = |n: u64| n.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        // (placed, or one a copy between buffers can't move)
        if !unplaced(layout, size) || !words(bytes) || !words(layout.offset) {
            self.asked(layout, size, "from");
            encoder.copy_buffer_to_texture(from, into, size);
            return;
        }
        let staged = self.scratch(through, bytes);
        encoder.copy_buffer_to_buffer(from.buffer, layout.offset, &staged, 0, bytes);
        let at_start = wgpu::TexelCopyBufferLayout { offset: 0, ..layout };
        encoder.copy_buffer_to_texture(wgpu::TexelCopyBufferInfo { buffer: &staged, layout: at_start }, into, size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a copy spans in a buffer: rows apart as laid out, the last row only as wide as the
    /// copy, as wgpu's buffer of its own for it is.
    #[test]
    fn a_copy_spans_its_rows_but_the_last_one_s_padding() {
        let layout =
            |bytes_per_row, rows_per_image| wgpu::TexelCopyBufferLayout { offset: 300, bytes_per_row, rows_per_image };
        let size = |width, height, depth_or_array_layers| wgpu::Extent3d { width, height, depth_or_array_layers };
        assert_eq!(spans(layout(Some(1024), None), size(10, 3, 1), 4), 2 * 1024 + 40);
        assert_eq!(spans(layout(Some(256), Some(1)), size(1, 1, 1), 4), 4);
        assert_eq!(spans(layout(None, None), size(7, 1, 1), 8), 56);
        assert_eq!(spans(layout(Some(512), Some(4)), size(16, 2, 3), 4), 2 * 4 * 512 + 512 + 64);
    }

    /// A copy is placed where its offset, and with several layers each layer's, is a multiple of
    /// 512 bytes; rows 256 bytes apart are placed as long as the layers start placed.
    #[test]
    fn a_copy_is_placed_where_each_layer_of_it_starts_at_a_multiple_of_512_bytes() {
        let layout = |offset, row, rows| wgpu::TexelCopyBufferLayout {
            offset,
            bytes_per_row: Some(row),
            rows_per_image: Some(rows),
        };
        let size = |height, layers| wgpu::Extent3d { width: 1, height, depth_or_array_layers: layers };
        assert!(!unplaced(layout(0, 256, 1), size(1, 1)));
        assert!(!unplaced(layout(1024, 256, 3), size(3, 1)));
        assert!(unplaced(layout(256, 256, 1), size(1, 1)));
        assert!(unplaced(layout(768, 512, 1), size(1, 1)));
        assert!(!unplaced(layout(512, 256, 2), size(2, 3)));
        assert!(unplaced(layout(0, 256, 3), size(3, 2)));
    }
}
