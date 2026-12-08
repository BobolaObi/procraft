//! A plugin's compute code (`gpu.compute`, docs/plugins/v2.md): one WGSL function, `work(i)`,
//! run once for each item over buffers of words, with everything around it written here (the
//! template in `shaders/plugin_compute_1.wgsl`).
//!
//! It is held to what a filter is held to (`plugin_filter.rs`), with the same checks and the
//! same rewriting: its text declares functions, constants and types, nothing else, and reaches
//! nothing of the template's but `load`, `store`, `items`, `canvas_size` and its values; its loops
//! pay from a budget each item has, so the most an item costs is known. The items go in pieces
//! small enough that even the worst of them is over long before an OS would step in, each sent
//! alone and waited for: a piece that takes far longer than any can counts as cut, and nothing of
//! the run is given back. An item whose loops ran out of their budget writes nothing more, and the
//! run says so.

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use super::plugin_filter::{BIG_STACK, COMPILE_LIMIT, Kind, read_kind};
use crate::{Gpu, GpuError};

const TEMPLATE: &str = include_str!("../shaders/plugin_compute_1.wgsl");
/// Where each value is in its uniform: up to sixteen.
const PLACES: [&str; 16] =
    ["a.x", "a.y", "a.z", "a.w", "b.x", "b.y", "b.z", "b.w", "c.x", "c.y", "c.z", "c.w", "d.x", "d.y", "d.z", "d.w"];
/// What an item may spend in loops, in roughly simple operations (as a filter's pixel).
pub const ITEM_BUDGET: u64 = 1 << 16;
/// The buffers a run may have: the template's three, beside its own.
pub const COMPUTE_BUFFERS: usize = 3;
/// The items a group runs.
const GROUP: u32 = 64;
/// What a piece may cost at the most, in items by what an item can spend (a filter's).
const WORK_AT_ONCE: u64 = 1 << 33;
/// A piece that takes this long isn't one that finished.
const PIECE_LIMIT: Duration = Duration::from_millis(1500);
/// The most a whole run may take: the plugin's message waits for it.
const WHOLE_LIMIT: Duration = Duration::from_secs(8);

pub(super) const COMPUTE: Kind = Kind {
    template: TEMPLATE,
    own_globals: &["host_u", "host_b0", "host_b1", "host_b2", "host_spent", "v", "host_budget"],
    given: &["load", "store", "items", "canvas_size"],
    entries: &["host_main"],
    entry: "work",
    places: &PLACES,
    budget: ITEM_BUDGET,
};

/// Compute code read and checked: nothing has run, and no GPU is needed.
pub struct ComputeCode {
    module: wgpu::naga::Module,
    worst: u64,
}

impl ComputeCode {
    /// The most an item can cost.
    pub fn worst(&self) -> u64 {
        self.worst
    }
}

/// Reads `text`, a plugin's compute code given values `keys` (plain names, in the order they are
/// handed), or says why it can't run.
pub fn read_compute(text: &str, keys: &[String]) -> Result<ComputeCode, String> {
    let code = read_kind(text, &COMPUTE, keys)?;
    let worst = code.worst();
    Ok(ComputeCode { module: code.into_module(), worst })
}

/// Compute code compiled for a device.
pub struct ComputeProgram {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    worst: u64,
}

/// Why a run gave nothing back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComputeStop {
    /// The GPU runs no compute code (an old OpenGL ES).
    Unsupported,
    /// A buffer the GPU can't hold.
    TooBig,
    /// An item's loops ran out of their budget.
    Spent,
    /// A piece took far longer than any can, or the run past its time.
    Cut,
    /// The device was lost.
    Lost,
    Failed(String),
}

/// How many items go in a piece, for code at `worst` an item.
pub fn items_at_once(worst: u64) -> u32 {
    let most = u64::from(u16::MAX) * u64::from(GROUP);
    u32::try_from((WORK_AT_ONCE / worst.max(1)).clamp(1, most)).unwrap_or(1)
}

impl Gpu {
    /// Compiles `code` for this device, on a stack of its own and waited for only so long, as a
    /// filter is.
    pub fn make_compute(&self, code: ComputeCode) -> Result<Arc<ComputeProgram>, GpuError> {
        if !self.computes() {
            return Err(GpuError::Failed("this GPU runs no compute code".to_owned()));
        }
        let (done, came) = mpsc::channel();
        let gpu = self.clone();
        let started =
            std::thread::Builder::new().name("plugin compute".into()).stack_size(BIG_STACK).spawn(move || {
                let _ = done.send(gpu.compute_pipeline(code));
            });
        started.map_err(|e| GpuError::Failed(e.to_string()))?;
        came.recv_timeout(COMPILE_LIMIT).map_err(|e| GpuError::Failed(format!("compiling compute code: {e}")))?
    }

    fn compute_pipeline(&self, code: ComputeCode) -> Result<Arc<ComputeProgram>, GpuError> {
        self.checked(|| {
            let device = &self.device;
            let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            };
            let storage = wgpu::BufferBindingType::Storage { read_only: false };
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("plugin compute"),
                entries: &[
                    entry(0, wgpu::BufferBindingType::Uniform),
                    entry(1, storage),
                    entry(2, storage),
                    entry(3, storage),
                    entry(4, storage),
                ],
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("plugin compute"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("plugin compute"),
                source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(code.module)),
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("plugin compute"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some("host_main"),
                compilation_options: Default::default(),
                // a plugin's own code: not kept for the next run
                cache: None,
            });
            Arc::new(ComputeProgram { pipeline, layout, worst: code.worst })
        })
    }

    /// Runs `program` for `items` items over `buffers` (whole words each, at most
    /// [`COMPUTE_BUFFERS`]), its values `values` in the order of its keys, on a canvas `canvas`
    /// in size: the buffers' bytes after, or why not.
    pub fn run_compute(
        &self,
        program: &ComputeProgram,
        values: &[f32],
        buffers: &[Vec<u8>],
        items: u32,
        canvas: (u32, u32),
    ) -> Result<Vec<Vec<u8>>, ComputeStop> {
        if buffers.is_empty() || buffers.len() > COMPUTE_BUFFERS || values.len() > PLACES.len() {
            return Err(ComputeStop::Failed("too many buffers or values".to_owned()));
        }
        let most = self.device.limits().max_storage_buffer_binding_size;
        if buffers.iter().any(|b| b.is_empty() || !b.len().is_multiple_of(4) || b.len() as u64 > most) {
            return Err(ComputeStop::TooBig);
        }
        let device = &self.device;
        let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        let made = self.checked(|| {
            let mut held: Vec<wgpu::Buffer> = buffers
                .iter()
                .map(|bytes| {
                    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("plugin compute buffer"),
                        size: bytes.len() as u64,
                        usage,
                        mapped_at_creation: false,
                    });
                    self.queue.write_buffer(&buffer, 0, bytes);
                    buffer
                })
                .collect();
            // the buffers it wasn't given: a word each, so every binding has its own
            while held.len() < COMPUTE_BUFFERS {
                let spare = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("plugin compute spare"),
                    size: 4,
                    usage,
                    mapped_at_creation: false,
                });
                self.queue.write_buffer(&spare, 0, &[0; 4]);
                held.push(spare);
            }
            let spent = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("plugin compute spent"),
                size: 4,
                usage,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&spent, 0, &[0; 4]);
            let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("plugin compute uniform"),
                size: 96,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            // the uniform at 0, the buffers at 1 to COMPUTE_BUFFERS, what was spent after them
            let entries: Vec<wgpu::BindGroupEntry> = std::iter::once(&uniform)
                .chain(&held)
                .chain(std::iter::once(&spent))
                .zip(0_u32..)
                .map(|(buffer, binding)| wgpu::BindGroupEntry { binding, resource: buffer.as_entire_binding() })
                .collect();
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("plugin compute"),
                layout: &program.layout,
                entries: &entries,
            });
            (held, spent, uniform, bind)
        });
        let (held, spent, uniform, bind) = made.map_err(|e| match e {
            GpuError::Lost => ComputeStop::Lost,
            other => ComputeStop::Failed(other.to_string()),
        })?;
        let finished = |gpu: &Gpu| -> Result<(), ComputeStop> {
            let waited =
                crate::poll(&gpu.device, wgpu::PollType::Wait { submission_index: None, timeout: Some(PIECE_LIMIT) });
            if gpu.is_lost() {
                return Err(ComputeStop::Lost);
            }
            waited.map(|_| ()).map_err(|_| ComputeStop::Cut)
        };
        let started = Instant::now();
        let at_once = items_at_once(program.worst);
        let mut first = 0_u32;
        while first < items {
            let end = first.saturating_add(at_once).min(items);
            // the values in the first 64 bytes, then where this piece runs, the items and the canvas
            let mut words = [0_u8; 96];
            let (placed, told) = words.split_at_mut(64);
            for (slot, value) in placed.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                *slot = value.to_le_bytes();
            }
            for (slot, word) in told.as_chunks_mut::<4>().0.iter_mut().zip([first, end, items, canvas.0, canvas.1]) {
                *slot = word.to_le_bytes();
            }
            self.queue.write_buffer(&uniform, 0, &words);
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("plugin compute") });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("plugin compute"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&program.pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.dispatch_workgroups((end - first).div_ceil(GROUP), 1, 1);
            }
            let sent = Instant::now();
            self.queue.submit([encoder.finish()]);
            finished(self)?;
            if sent.elapsed() >= PIECE_LIMIT || started.elapsed() >= WHOLE_LIMIT {
                return Err(ComputeStop::Cut);
            }
            first = end;
        }
        let mut read = Vec::with_capacity(buffers.len() + 1);
        for buffer in held.iter().take(buffers.len()).chain([&spent]) {
            read.push(self.read_compute_buffer(buffer)?);
        }
        let spent = read.pop().unwrap_or_default();
        if spent.iter().any(|b| *b != 0) {
            return Err(ComputeStop::Spent);
        }
        Ok(read)
    }

    /// A storage buffer's bytes, copied out and waited for.
    fn read_compute_buffer(&self, buffer: &wgpu::Buffer) -> Result<Vec<u8>, ComputeStop> {
        let size = buffer.size();
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("plugin compute read"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("plugin compute read") });
        encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, size);
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        staging.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = crate::poll(&self.device, wgpu::PollType::Wait { submission_index: None, timeout: Some(PIECE_LIMIT) });
        if self.is_lost() {
            return Err(ComputeStop::Lost);
        }
        match rx.recv_timeout(PIECE_LIMIT) {
            Ok(Ok(())) => {}
            _ => return Err(ComputeStop::Cut),
        }
        let bytes = staging.slice(..).get_mapped_range().map(|view| view.to_vec());
        staging.unmap();
        bytes.map_err(|_| ComputeStop::Cut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    fn words(bytes: &[u8]) -> Vec<u32> {
        bytes.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect()
    }

    fn bytes(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn compute_code_reaches_only_what_it_is_given() {
        assert!(read_compute("fn work(i: u32) { store(1u, i, load(0u, i) + u32(v.k)); }", &keys(&["k"])).is_ok());
        let refused = [
            ("fn other(i: u32) {}", "it has no work function"),
            ("fn work(i: u32) { host_b0[i] = 1u; }", "app's"),
            ("var<private> mine: u32;\nfn work(i: u32) {}", "global"),
            ("@group(0) @binding(9) var<storage, read_write> sneaky: array<u32>;\nfn work(i: u32) {}", "global"),
            ("fn work(i: u32) {}\n@compute @workgroup_size(1) fn mine() {}", "entry points"),
            ("fn load(a: u32, b: u32) -> u32 { return 0u; }\nfn work(i: u32) {}", "app's"),
        ];
        for (text, why) in refused {
            let said = read_compute(text, &[]).err().unwrap_or_else(|| panic!("{text} was taken"));
            assert!(said.contains(why), "{text}: {said}");
        }
        // a loop pays from the item's budget, so the most an item costs is known
        let looping = read_compute("fn work(i: u32) { var n = 0u; loop { n += 1u; if n > 9u { break; } } }", &[]);
        assert!(looping.unwrap().worst() >= ITEM_BUDGET);
        assert!(items_at_once(ITEM_BUDGET) >= GROUP);
        assert_eq!(items_at_once(1), u32::from(u16::MAX) * GROUP);
    }

    #[test]
    fn each_item_runs_once_over_its_buffers_and_a_loop_that_never_ends_stops_spent() {
        let Ok(gpu) = Gpu::headless() else { return };
        if !gpu.computes() {
            return;
        }
        // more items than one piece takes when looping, and a count no group size divides
        let items = items_at_once(ITEM_BUDGET + 200) * 2 + 37;
        let code = "fn work(i: u32) {
            var n = 0u;
            for (var k = 0u; k < 3u; k++) { n += 1u; }
            store(1u, i, load(1u, i) + load(0u, i) * n + u32(v.add));
            if i == 0u { store(2u, 0u, items()); store(2u, 1u, canvas_size().x); }
        }";
        let program = gpu.make_compute(read_compute(code, &keys(&["add"])).unwrap()).unwrap();
        let input: Vec<u32> = (0..items).collect();
        let buffers = [bytes(&input), vec![0; items as usize * 4], vec![0; 8]];
        let out = gpu.run_compute(&program, &[5.0], &buffers, items, (640, 480)).unwrap();
        let made = words(&out[1]);
        assert!(made.iter().enumerate().all(|(i, w)| *w == i as u32 * 3 + 5), "an item ran twice or not at all");
        assert_eq!(words(&out[2]), vec![items, 640]);
        assert_eq!(words(&out[0]), input, "a buffer only read comes back as it went");
        // reading or writing past a buffer's end reaches nothing
        let past = "fn work(i: u32) { store(0u, i + 1000000u, 7u); store(0u, i, load(0u, i + 1000000u) + 1u); }";
        let program = gpu.make_compute(read_compute(past, &[]).unwrap()).unwrap();
        assert_eq!(words(&gpu.run_compute(&program, &[], &[vec![0; 16]], 4, (1, 1)).unwrap()[0]), vec![1; 4]);
        // the budget, not the GPU, ends it
        let forever = "fn work(i: u32) { var n = 0u; loop { n += 1u; store(0u, i, n); } }";
        let program = gpu.make_compute(read_compute(forever, &[]).unwrap()).unwrap();
        let started = Instant::now();
        assert_eq!(gpu.run_compute(&program, &[], &[vec![0; 256]], 64, (1, 1)), Err(ComputeStop::Spent));
        assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
    }
}
