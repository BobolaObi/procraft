//! Version 2 plugins' long work (docs/plugins/v2.md, "Background jobs" and "GPU compute"): the
//! shared host's `jobs` and `gpu` on this app's plugins, artwork and GPU.
//!
//! - Jobs: every plugin's in one [`jobs`] table; a job's messages go onto its plugin's queue; its
//!   card shows each job with a switch that cancels it (`<id>/jobs/<job>`); a plugin stopping
//!   cancels its own.
//! - GPU compute: on a GPU of the plugins' own, made the first time one is asked for (as the
//!   app's other work off the canvas is), never the canvas's, so a plugin's run never holds up a
//!   frame. Layers are read and written as `read_pixels`/`write_pixels` are, the writes one step
//!   with the rest of the plugin's message.

use std::sync::{Arc, Mutex, OnceLock, Weak};

use craft_plugin_host::gpu::{self, ComputeRunner, Layers, Refusal};
use craft_plugin_host::jobs::{JobSink, Jobs};
use serde_json::{Value, json};

use crate::plugin_host::{HostShared, HostState};
use crate::plugins::{PluginControl, PluginSwitch};

/// Every plugin's jobs.
pub(crate) fn jobs() -> &'static Arc<Jobs> {
    static JOBS: OnceLock<Arc<Jobs>> = OnceLock::new();
    JOBS.get_or_init(|| Arc::new(Jobs::default()))
}

/// Where a plugin's jobs tell it what they did: its queue, its card shown again after.
struct ToPlugin(Weak<HostShared>);

impl JobSink for ToPlugin {
    fn post(&self, _plugin: &str, message: Value) {
        if let Some(shared) = self.0.upgrade() {
            shared.mark_dirty();
            shared.post(message);
        }
    }
}

/// `jobs.start`, `jobs.cancel`, `jobs.list` for the plugin `state` is.
pub(crate) fn jobs_call(state: &HostState, method: &str, args: &Value) -> Result<Value, Refusal> {
    let shared = &state.shared;
    match method {
        "jobs.start" => {
            let name =
                args.get("name").and_then(Value::as_str).ok_or(("bad_arguments", "`name` must be text".to_owned()))?;
            let input = args.get("input").cloned().unwrap_or(Value::Null);
            let store = shared.store.as_deref().ok_or(("refused", "its code isn't kept".to_owned()))?;
            let (_, code) = crate::plugin_file::read_code(store, &shared.id, &shared.version)
                .ok_or(("refused", "its code couldn't be read again".to_owned()))?;
            let sink = Arc::new(ToPlugin(Arc::downgrade(shared)));
            let job = jobs().start(&shared.id, name, input, code.into(), sink)?;
            shared.mark_dirty();
            Ok(json!({ "job": job }))
        }
        "jobs.cancel" => {
            let job = args.get("job").and_then(Value::as_u64);
            let job = job.ok_or(("bad_arguments", "`job` must be a job's number".to_owned()))?;
            Ok(json!({ "cancelled": jobs().cancel(&shared.id, job) }))
        }
        _ => Ok(Value::Array(jobs().list(&shared.id).iter().map(|j| j.to_json()).collect())),
    }
}

/// The key a job of plugin `id`'s shows by on its card: no control's (a control's key has no
/// `/`).
fn job_key(id: &str, job: u64) -> String {
    format!("{id}/jobs/{job}")
}

/// The plugin and job of a job's key on a card.
pub(crate) fn job_of_key(key: &str) -> Option<(&str, u64)> {
    let (id, job) = key.split_once("/jobs/")?;
    (!id.is_empty() && !id.contains('/')).then_some(())?;
    Some((id, job.parse().ok()?))
}

/// What a job is labelled on its card.
fn job_label(name: &str, running: bool, done: f32) -> String {
    if !running {
        format!("Waiting: {name}")
    } else if done > 0.0 {
        format!("Working: {name}, {}%", (done * 100.0).round() as u32)
    } else {
        format!("Working: {name}")
    }
}

/// Plugin `id`'s jobs on its card, each a switch on while it runs: turned off, it is cancelled.
pub(crate) fn job_rows(id: &str) -> Vec<PluginControl> {
    let listed = jobs().list(id).into_iter().filter(|job| !job.cancelling);
    let row = |job: craft_plugin_host::jobs::JobInfo| PluginControl::Switch {
        control: PluginSwitch {
            key: job_key(id, job.job),
            label: job_label(&job.name, job.running, job.done),
            on: true,
            starts: false,
        },
    };
    listed.map(row).collect()
}

/// A job's switch on a card turned: off cancels it. Whether there was such a job.
pub(crate) fn job_switched(key: &str, on: bool) -> bool {
    let Some((id, job)) = job_of_key(key) else { return false };
    let there = jobs().list(id).iter().any(|j| j.job == job);
    if there && !on {
        jobs().cancel(id, job);
    }
    there
}

// ---- GPU compute

/// The plugins' GPU, made the first time one is asked for; none where there is no GPU.
fn plugin_gpu() -> Option<procraft_gpu::Gpu> {
    static GPU: OnceLock<Mutex<Option<Option<procraft_gpu::Gpu>>>> = OnceLock::new();
    let mut held = GPU.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // a GPU lost is made again at the next run
    if held.as_ref().is_some_and(|gpu| gpu.as_ref().is_some_and(|g| g.is_lost())) {
        *held = None;
    }
    held.get_or_insert_with(|| procraft_gpu::Gpu::headless().ok()).clone()
}

/// The last programs compiled, by their code and keys: a plugin running the same code again
/// isn't compiled again.
type Compiled = Vec<((String, Vec<String>), Arc<procraft_gpu::ComputeProgram>)>;

fn compiled() -> &'static Mutex<Compiled> {
    static COMPILED: OnceLock<Mutex<Compiled>> = OnceLock::new();
    COMPILED.get_or_init(|| Mutex::new(Vec::new()))
}

/// How many compiled programs are kept.
const KEPT_PROGRAMS: usize = 8;

/// This app's GPU running plugins' compute code.
pub(crate) struct GpuRunner;

impl ComputeRunner for GpuRunner {
    fn run(
        &self,
        code: &str,
        keys: &[String],
        values: &[f32],
        buffers: Vec<Vec<u8>>,
        items: u32,
        canvas: (u32, u32),
    ) -> Result<Vec<Vec<u8>>, Refusal> {
        let gpu = plugin_gpu().ok_or(("unsupported", "there is no GPU to run it on".to_owned()))?;
        if !gpu.computes() {
            return Err(("unsupported", "this device's GPU runs no compute code".to_owned()));
        }
        let key = (code.to_owned(), keys.to_vec());
        let kept = compiled()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, p)| Arc::clone(p));
        let program = match kept {
            Some(program) => program,
            None => {
                let checked = procraft_gpu::read_compute(code, keys).map_err(|why| ("bad_code", why))?;
                let program = gpu.make_compute(checked).map_err(|e| ("failed", e.to_string()))?;
                let mut kept = compiled().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                kept.insert(0, (key, Arc::clone(&program)));
                kept.truncate(KEPT_PROGRAMS);
                program
            }
        };
        gpu.run_compute(&program, values, &buffers, items, canvas).map_err(|stop| match stop {
            procraft_gpu::ComputeStop::Unsupported => {
                ("unsupported", "this device's GPU runs no compute code".to_owned())
            }
            procraft_gpu::ComputeStop::TooBig => ("too_big", "a buffer is more than this GPU holds".to_owned()),
            procraft_gpu::ComputeStop::Spent => ("spent", "an item's loops ran out of their budget".to_owned()),
            procraft_gpu::ComputeStop::Cut => ("too_slow", "the GPU took too long: nothing was kept".to_owned()),
            procraft_gpu::ComputeStop::Lost => ("failed", "the GPU was lost".to_owned()),
            procraft_gpu::ComputeStop::Failed(why) => ("failed", why),
        })
    }
}

/// The artwork open, as a plugin's run reaches its layers.
struct SessionLayers<'a> {
    state: &'a mut HostState,
    size: (u32, u32),
}

impl SessionLayers<'_> {
    /// The whole canvas, as `read_pixels` and `write_pixels` take a rectangle.
    fn whole(&self) -> Option<procraft_engine::geom::IRect> {
        let (w, h) = (i32::try_from(self.size.0).ok()?, i32::try_from(self.size.1).ok()?);
        crate::plugin_commands::rect_on(self.size, 0, 0, w, h).map(|(rect, _)| rect)
    }
}

impl Layers for SessionLayers<'_> {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn read(&mut self, layer: u64) -> Option<Vec<u8>> {
        let session = self.state.reading()?;
        let rect = self.whole()?;
        session.shared.lock().layer_part(procraft_engine::document::LayerId(layer), rect)
    }

    fn write(&mut self, layer: u64, rgba: &[u8]) -> bool {
        let Some(rect) = self.whole() else { return false };
        let Some(session) = self.state.changing() else { return false };
        session.plugin_write(layer, rect, rgba.to_vec())
    }
}

/// `gpu.compute { … }` for the plugin `state` is, on the artwork open.
pub(crate) fn compute(state: &mut HostState, args: &Value) -> Result<Value, Refusal> {
    let session = state.reading().ok_or(("no_document", "no artwork is open".to_owned()))?;
    let info = session.info();
    let mut layers = SessionLayers { state, size: (info.width, info.height) };
    gpu::compute(args, &mut layers, &GpuRunner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_s_card_key_reads_back_and_its_label_says_how_far_it_is() {
        assert_eq!(job_of_key(&job_key("jane.hello", 7)), Some(("jane.hello", 7)));
        assert_eq!(job_of_key("jane.hello/folders/1"), None);
        assert_eq!(job_of_key("/jobs/1"), None);
        assert_eq!(job_of_key("a/b/jobs/1"), None);
        assert_eq!(job_of_key("jane.hello/jobs/x"), None);
        assert_eq!(job_label("count", false, 0.0), "Waiting: count");
        assert_eq!(job_label("count", true, 0.0), "Working: count");
        assert_eq!(job_label("count", true, 0.426), "Working: count, 43%");
    }

    /// Words of a canvas 3 × 2: each layer's pixels as the host hands them.
    struct Two(std::collections::HashMap<u64, Vec<u8>>);

    impl Layers for Two {
        fn size(&self) -> (u32, u32) {
            (3, 2)
        }
        fn read(&mut self, layer: u64) -> Option<Vec<u8>> {
            self.0.get(&layer).cloned()
        }
        fn write(&mut self, layer: u64, rgba: &[u8]) -> bool {
            self.0.insert(layer, rgba.to_vec()).is_some()
        }
    }

    #[test]
    fn a_plugin_s_compute_code_runs_on_the_gpu_over_a_layer_and_writes_another() {
        if plugin_gpu().is_none_or(|g| !g.computes()) {
            eprintln!("no GPU with compute here: nothing run");
            return;
        }
        let mut layers = Two([(1, (1..25).collect()), (2, vec![0; 24])].into_iter().collect());
        // the colour flipped, alpha kept, and a value added to red
        let code = "fn work(i: u32) {
            let p = load(0u, i);
            let flipped = (~p & 0xffffffu) | (p & 0xff000000u);
            store(0u, i, flipped + u32(v.lift));
        }";
        let args = json!({ "code": code, "items": 6, "values": { "lift": 1 },
            "buffers": [{ "name": "pixels", "layer": 1 }], "outputs": [{ "buffer": "pixels", "layer": 2 }] });
        let started = std::time::Instant::now();
        let answer = gpu::compute(&args, &mut layers, &GpuRunner).unwrap();
        assert_eq!(answer["written"], json!([2]));
        let want: Vec<u8> = (1..25_u8)
            .collect::<Vec<_>>()
            .chunks(4)
            .flat_map(|p| [(!p[0]).wrapping_add(1), !p[1], !p[2], p[3]])
            .collect();
        assert_eq!(layers.0[&2], want);
        // the same code again isn't compiled again
        let again = std::time::Instant::now();
        gpu::compute(&args, &mut layers, &GpuRunner).unwrap();
        eprintln!("first run {:?}, again {:?}", started.elapsed() - again.elapsed(), again.elapsed());
        // code that reaches past what it is given never runs
        let sneaky = json!({ "code": "fn work(i: u32) { host_b0[i] = 0u; }", "items": 1,
            "buffers": [{ "name": "a", "size": 4 }], "outputs": [] });
        assert_eq!(gpu::compute(&sneaky, &mut layers, &GpuRunner).unwrap_err().0, "bad_code");
    }
}
