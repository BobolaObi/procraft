// A plugin's compute code (gpu.compute): its `work(i)` run once for each item, given `load`,
// `store`, `items`, `canvas_size` and its values as `v`. Everything here is the app's; the
// plugin's text follows it, checked (plugin_compute.rs).

struct HostUniform {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    d: vec4<f32>,
    // this piece's items, first to end, of count in all
    first: u32,
    end: u32,
    count: u32,
    width: u32,
    height: u32,
    host_pad0: u32,
    host_pad1: u32,
    host_pad2: u32,
}

@group(0) @binding(0) var<uniform> host_u: HostUniform;
@group(0) @binding(1) var<storage, read_write> host_b0: array<u32>;
@group(0) @binding(2) var<storage, read_write> host_b1: array<u32>;
@group(0) @binding(3) var<storage, read_write> host_b2: array<u32>;
// set once an item ran out of its budget
@group(0) @binding(4) var<storage, read_write> host_spent: array<atomic<u32>>;

struct HostValues { /*VALUES*/ }
var<private> v: HostValues;

// What this item may still spend; -1 once it ran out. Every loop pays from it as it goes round.
var<private> host_budget: i32 = /*BUDGET*/;

fn load(host_buffer: u32, host_at: u32) -> u32 {
    if (host_buffer == 0u && host_at < arrayLength(&host_b0)) {
        return host_b0[host_at];
    }
    if (host_buffer == 1u && host_at < arrayLength(&host_b1)) {
        return host_b1[host_at];
    }
    if (host_buffer == 2u && host_at < arrayLength(&host_b2)) {
        return host_b2[host_at];
    }
    return 0u;
}

fn store(host_buffer: u32, host_at: u32, host_word: u32) {
    // an item that ran out of its budget writes nothing more
    if (host_budget < 0) {
        return;
    }
    if (host_buffer == 0u && host_at < arrayLength(&host_b0)) {
        host_b0[host_at] = host_word;
    } else if (host_buffer == 1u && host_at < arrayLength(&host_b1)) {
        host_b1[host_at] = host_word;
    } else if (host_buffer == 2u && host_at < arrayLength(&host_b2)) {
        host_b2[host_at] = host_word;
    }
}

fn items() -> u32 {
    return host_u.count;
}

fn canvas_size() -> vec2<u32> {
    return vec2<u32>(host_u.width, host_u.height);
}

@compute @workgroup_size(64)
fn host_main(@builtin(global_invocation_id) host_id: vec3<u32>) {
    let host_item = host_u.first + host_id.x;
    if (host_item >= host_u.end) {
        return;
    }
    v = HostValues(/*READ*/);
    work(host_item);
    if (host_budget < 0) {
        atomicStore(&host_spent[0], 1u);
    }
}
