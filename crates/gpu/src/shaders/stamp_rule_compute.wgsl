// Stamps laid by their stroke's rule in a compute pass (see stamp_rule.wgsl), each pixel written
// once into a buffer copied into the stroke after.

// The part of the canvas worked on: its corner, its tiles across, and the rule (1: gradual,
// 2: towards the transfer, which the pass takes as its constant instead); then for each tile where
// its stamps begin after them and how many lots of them there are (see the canvas's `rule_tiles`).
@group(0) @binding(1) var<storage, read> rule_stamps: array<f32>;
@group(0) @binding(2) var<storage, read> rule_tiles: array<u32>;
// the stroke as it stands before these stamps, and where the part goes, a row of RULE_ROW
// pixels each, as half floats
@group(0) @binding(3) var rule_before: texture_2d<f32>;
@group(0) @binding(4) var<storage, read_write> rule_out: array<vec2<u32>>;
// the layer as it was before the stroke (see `rule_layer_at`)
@group(0) @binding(8) var rule_layer: texture_2d<f32>;

fn rule_float(b: u32) -> f32 {
    return rule_stamps[b];
}

fn rule_word(i: u32) -> u32 {
    return rule_tiles[i];
}

// the stroke's layer at canvas pixel `px` as it was before the stroke, premultiplied
fn rule_layer_at(px: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(rule_layer));
    return textureLoad(rule_layer, clamp(px, vec2<i32>(0), size - 1), 0);
}

// The rule the pass lays by (see rule_laid), set as its pipeline is made: a pass for each.
override RULE: u32 = 1u;

// Whether the pass works out what each stamp is once for its tile's pixels, a batch of stamps at a
// time (see `rule_laid_batched`; pipelines of their own for strokes of shapes), else each pixel for
// itself (`rule_laid`, as the fragment passes lay a rule).
override RULE_BATCHED: bool = true;

// The canvas pixel part pixel `at` is (see `rule_tiles`), and whether it is on the canvas.
fn rule_pixel(at: vec2<u32>) -> vec2<i32> {
    return vec2<i32>(bitcast<i32>(rule_tiles[0]), bitcast<i32>(rule_tiles[1])) + vec2<i32>(at);
}

fn rule_on_canvas(px: vec2<i32>) -> bool {
    let size = vec2<i32>(textureDimensions(rule_before));
    return px.x < size.x && px.y < size.y;
}

// The stroke as it stands at canvas pixel `px`, which may be off the canvas (a pixel of a tile
// the canvas's edge cuts, worked out with the rest of its tile but not written).
fn rule_shown(px: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(rule_before));
    return textureLoad(rule_before, clamp(px, vec2<i32>(0), size - 1), 0);
}

// The stamps of a tile's list worked out at once, at most (see `rule_laid_batched`).
const RULE_BATCH: u32 = 32u;

// What a stamp of the tile's list is, worked out from it alone: what `rule_stamp` and
// `stamp_paint_within` (stamp.wgsl) work out of it for each pixel, the same expressions.
struct RulePrep {
    // its middle, and its turn's cosine and sine
    at: vec4<f32>,
    // its half size each way, and how far its quad reaches in those
    size: vec4<f32>,
    // its radius, its cover, its transfer (0 to 1), and bits: 1 in the stroke's own colour, 2
    // laid behind, 4 its grain read mirrored, 8 its pressure's bleed
    paint: vec4<f32>,
    // where its middle is in a moving grain, and its patch's turn's cosine and sine
    grain: vec4<f32>,
    // how much of its quad it is across each way, its shape image (the layer's bits), the mip level
    // its shape is read at
    fill: vec4<f32>,
    // its colour, and its tilt's gradation
    colour: vec4<f32>,
    // the bleed: one and its contrast, and what it takes off; its grain's tile size and depth
    bleed: vec4<f32>,
    // the round tip's rim: where its falloff begins and ends (`sharp`), and its levels' texel, twice
    round: vec4<f32>,
    // and how far between its levels it reads, its falloff smoothed from and to, and the share of
    // a pixel a tip under a pixel across covers
    round2: vec4<f32>,
    // its finish (how strongly a lightness map shows, the sharpness threshold and its soft share)
    // and the mip level its grain is read at
    finish: vec4<f32>,
    // the size of the level an unfiltered grain of its own is read at
    grain2: vec4<f32>,
}

var<workgroup> rule_preps: array<RulePrep, RULE_BATCH>;
// the highest transfer among the batch's stamps (its bits), and whether all are in the stroke's own
// colour
var<workgroup> rule_top: atomic<u32>;
var<workgroup> rule_all_own: atomic<u32>;
// whether any of the tile's pixels takes something from the batch (else no stamp of it is worked out)
var<workgroup> rule_need: atomic<u32>;

// What stamp `k` (listed as `listed`) is, for every pixel of the tile (see `RulePrep`).
fn rule_prep(k: u32, listed: u32) -> RulePrep {
    let b = k * RULE_STAMP_FLOATS;
    var o: RulePrep;
    // (as `rule_stamp`)
    let center = vec2<f32>(rule_float(b), rule_float(b + 1u));
    let radius = rule_float(b + 2u);
    let angle = rule_float(b + 4u);
    let roundness = rule_float(b + 5u);
    let r = max(radius, select(0.25, 0.01, su.shape >= 0));
    let half = vec2<f32>(r, max(r * roundness, 1e-3));
    let c = cos(angle);
    let s = sin(angle);
    let apron = select(vec2<f32>(1.0), round_apron(half), su.shape < 0 && su.shape_sharp == 0u);
    let reach = (half + apron) / half;
    o.at = vec4<f32>(center, c, s);
    o.size = vec4<f32>(half, reach);
    let grain_offset = vec2<f32>(rule_float(b + 6u), rule_float(b + 7u));
    let flip = vec2<f32>(rule_float(b + 8u), rule_float(b + 9u));
    let tint = vec4<f32>(rule_float(b + 10u), rule_float(b + 11u), rule_float(b + 12u), rule_float(b + 13u));
    let look = vec4<f32>(rule_float(b + 14u), rule_float(b + 15u), rule_float(b + 16u), rule_float(b + 17u));
    let more = vec4<f32>(rule_float(b + 18u), rule_float(b + 19u), rule_float(b + 20u), rule_float(b + 21u));
    let turn = rule_float(b + 23u);
    let tip = rule_float(b + 24u);
    // (as `grain_read`)
    let gc = cos(turn);
    let gs = sin(turn);
    o.grain = vec4<f32>(grain_offset, gc, gs);
    let fill = flip * half / (half + QUAD_REACH);
    // (as `stamp_paint_within`: the shape's mip level)
    let side = f32(textureDimensions(shapes).x);
    let lod = clamp(log2(0.5 * side / narrow_reach(r, fill)), 0.0, su.shape_lod_cap + log2(side / 256.0));
    o.fill = vec4<f32>(fill, bitcast<f32>(su.shape + tip_of(tip)), lod);
    o.colour = vec4<f32>(mix(tinted(su.color.rgb, tint, rule_float(b + 22u)), su.secondary.rgb, look.z), look.w);
    let bits = select(0u, 1u, listed >= RULE_OWN_STAMP) | select(0u, 2u, tip < 0.0) | select(0u, 4u, look.y < 0.0)
        | select(0u, 8u, more.y > 0.0);
    o.paint = vec4<f32>(r, rule_float(b + 3u), clamp(more.z, 0.0, 1.0), bitcast<f32>(bits));
    // the pressure's bleed
    let bleed = 8.0 * more.y;
    let off = bleed / sqrt(max(bleed * more.x, 1e-4));
    // the moving grain's tile size, depth and level
    let scale = su.grain_scale * abs(look.y);
    let depth = clamp(su.grain_depth * look.x, 0.0, 1.0);
    o.bleed = vec4<f32>(1.0 + bleed, off, scale, depth);
    let g_lod = max(log2(su.grain_side / scale), 0.0);
    o.finish = vec4<f32>(rule_float(b + 25u), rule_float(b + 26u), rule_float(b + 27u), g_lod);
    // (the size of its level, where an unfiltered grain of its own is read texel by texel)
    var grain_level = vec2<f32>(0.0);
    if (su.grain >= 0 && su.grain_sharp == 1u && su.grain_side > 256.0) {
        grain_level = vec2<f32>(textureDimensions(grains, i32(round(g_lod))));
    }
    o.grain2 = vec4<f32>(grain_level, 0.0, 0.0);
    // (as `round_cover` in blend.wgsl, from the radius alone)
    let inner = min(su.hardness, 0.999) * r;
    let outer = r + 0.5;
    let quad = 2.0 * (r / ROUND_SHARE + ROUND_QUAD_REACH);
    let coarsest = 256.0 / exp2(su.shape_lod_cap);
    let level_at = clamp(log2(ROUND_SIDE / quad), 0.0, log2(ROUND_SIDE / coarsest));
    let level = floor(level_at);
    let between = level_at - level;
    let t = quad * exp2(level) / ROUND_SIDE;
    let spread = mix(t * t, 4.0 * t * t, between) * 0.25;
    let width = sqrt((outer - inner) * (outer - inner) + 20.0 * spread);
    let middle = 0.5 * (inner + outer);
    o.round = vec4<f32>(inner, outer, t, 2.0 * t);
    o.round2 = vec4<f32>(between, max(middle - 0.5 * width, 0.0), middle + 0.5 * width, min(r * 2.0, 1.0));
    return o;
}

// The highest transfer a stamp's (`t`) bits count for among the batch's: none below 0; and as
// high as any (1) where it isn't a number, so that no pixel passes the batch over for it.
fn rule_top_bits(t: f32) -> u32 {
    var bits = 0x3f800000u;
    if (t == t) {
        bits = select(0u, bitcast<u32>(t), t > 0.0);
    }
    return bits;
}

// Stamp `i` of the batch's premultiplied paint at a pixel `d` from its middle, `q` in its own
// frame, of which `within` is selected: `stamp_paint_within` (stamp.wgsl) from what the stamp is
// worked out to be (see `RulePrep`), each step the same.
fn rule_paint_batched(i: u32, d: vec2<f32>, q: vec2<f32>, within: f32, grain_turn: vec2<f32>) -> vec4<f32> {
    let paint = rule_preps[i].paint;
    let r = paint.x;
    let bits = bitcast<u32>(paint.w);
    let fill = rule_preps[i].fill;
    var a = 0.0;
    var colour = rule_preps[i].colour.rgb;
    let finish = rule_preps[i].finish;
    if (su.shape < 0) {
        let rim = rule_preps[i].round;
        let rim2 = rule_preps[i].round2;
        let dd = length(q) * r;
        if (su.shape_sharp == 1u) {
            a = min(clamp(r - dd + 0.5, 0.0, 1.0), 1.0 - smoothstep(rim.x, rim.y, dd));
        } else {
            let edge = mix(round_spline_cover((r - dd) / rim.z), round_spline_cover((r - dd) / rim.w), rim2.x);
            let soft = 1.0 - smoothstep(rim2.y, rim2.z, dd);
            a = min(edge, soft);
        }
    } else {
        let uv = q * fill.xy * 0.5 + 0.5;
        let layer = bitcast<i32>(fill.z);
        let inside = all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
        var t = textureSampleLevel(shapes, shape_smp, uv, layer, fill.w);
        if (su.shape_sharp == 1u) {
            t = shape_texel(uv, layer);
        }
        var s = t.r;
        if (su.tip_kind > 0u) {
            s = t.a;
            colour = tip_colour(colour, t, finish.x);
        }
        a = select(0.0, s, inside);
    }
    if (finish.y > 0.0) {
        let tolerance = 1.0 - finish.y;
        if (a > tolerance) {
            a = 1.0;
        } else if (a <= (1.0 - finish.z) * tolerance) {
            a = 0.0;
        }
    }
    let bleed = rule_preps[i].bleed;
    if (su.grain >= 0) {
        // (as `grain_read`, then turned as the grain is)
        let grain = rule_preps[i].grain;
        let way = select(d, vec2<f32>(d.x, -d.y), (bits & 4u) != 0u);
        let at = grain.xy + vec2<f32>(way.x * grain.z - way.y * grain.w, way.x * grain.w + way.y * grain.z);
        let gc = grain_turn.x;
        let gs = grain_turn.y;
        let g_uv = vec2<f32>(at.x * gc - at.y * gs, at.x * gs + at.y * gc) / bleed.z;
        let sharp = su.grain_sharp == 1u;
        let own = su.grain_side > 256.0;
        let g_lod = finish.w;
        var raw = textureSampleLevel(grains, grain_smp, g_uv, su.grain, select(g_lod, 0.0, sharp && !own)).r;
        if (sharp) {
            if (own) {
                let l = i32(round(g_lod));
                raw = textureLoad(grains, vec2<i32>(fract(g_uv) * rule_preps[i].grain2.xy), su.grain, l).r;
            } else {
                raw = sharp_grain(raw, g_uv);
            }
        }
        let g = clamp((raw - 0.5) * (1.0 + su.grain_contrast) + 0.5 + su.grain_brightness, 0.0, 1.0);
        let depth = bleed.w;
        if (su.grain_blend == TEXTURE_LIGHTNESS) {
            colour = lightness_from(colour, g, depth);
        } else if (su.grain_blend == TEXTURE_GRADIENT) {
            colour = mix(colour, mix(su.color.rgb, su.secondary.rgb, g), depth);
        } else {
            a = grain_combine(a, g, depth, su.grain_blend);
        }
    }
    let gradation = rule_preps[i].colour.w;
    if (gradation > 0.0) {
        let down = clamp(q.y * fill.y * 0.5 + 0.5, 0.0, 1.0);
        let g = 1.0 - gradation * (1.0 - down);
        a = a * g * g * g;
    }
    if ((bits & 8u) != 0u) {
        a = clamp(bleed.x * a - bleed.y, 0.0, 1.0);
    }
    if (su.shape < 0) {
        let small = rule_preps[i].round2.w;
        a = a * small * small;
    }
    a = a * paint.y * within;
    return vec4<f32>(colour * a, a);
}

// `rule_laid` (stamp_rule.wgsl) for every pixel of tile `tile` at once, `lane` the pixel's place
// in it (`on`: on the canvas; the rest of the tile's pixels work with it but come to nothing): the
// tile's stamps a batch at a time, what each is worked out once for all of the tile's pixels (its
// middle, size and turn, its colour, its shape's level, its grain's place and level, ...) by a
// pixel each, rather than by each of the 256 pixels for each stamp, then each pixel going through
// the batch as `rule_laid` goes through the list, each step the same. Laid towards the transfer, a
// pixel already as far as every stamp of the batch takes it passes the whole batch over, as it
// would pass over each of them; and a batch every pixel of the tile passes over isn't worked out
// at all. For a stroke of shapes (a big watercolour dual brush's own stamps, through a shape and a
// moving grain): there a Legion's Adreno 750, its screen off, took a fifth less over them. Its
// second's round tip has little to work out a stamp, its tiles mostly full under hundreds of stamps: it is laid pixel
// by pixel, by a pipeline without the batch's code and memory.
fn rule_laid_batched(paint_in: vec4<f32>, px: vec2<i32>, tile: vec2<u32>, lane: u32, on: bool, rule: u32) -> vec4<f32> {
    let across = rule_word(2u);
    let entry = 4u + 2u * (tile.y * across + tile.x);
    var next = rule_word(entry);
    let lots = rule_word(entry + 1u) & (RULE_FRESH - 1u);
    var paint = paint_in;
    let p = vec2<f32>(px) + 0.5;
    // (read as the first stamp reaches the pixel, as `rule_laid` reads them)
    var before = vec4<f32>(0.0);
    var within = 0.0;
    var read = false;
    let grain_turn = vec2<f32>(cos(su.grain_rotation), sin(su.grain_rotation));
    for (var l = 0u; l < lots; l++) {
        // (the tile's lots one after another, as `rule_laid` takes them)
        let count = rule_word(next);
        let first = next + 2u;
        next = first + count;
        if (l > 0u) {
            paint = halves(paint);
        }
        for (var base = 0u; base < count; base += RULE_BATCH) {
            let n = min(RULE_BATCH, count - base);
            if (lane == 0u) {
                atomicStore(&rule_top, 0u);
                atomicStore(&rule_all_own, 1u);
                atomicStore(&rule_need, 0u);
            }
            workgroupBarrier();
            // the batch's stamps' transfers and colours first: what a pixel needs to pass it over
            var listed = 0u;
            if (lane < n) {
                listed = rule_word(first + base + lane);
                let k = listed & (RULE_OWN_STAMP - 1u);
                atomicMax(&rule_top, rule_top_bits(clamp(rule_float(k * RULE_STAMP_FLOATS + 20u), 0.0, 1.0)));
                if (listed < RULE_OWN_STAMP) {
                    atomicStore(&rule_all_own, 0u);
                }
            }
            workgroupBarrier();
            // (towards the transfer, a pixel past every stamp of the batch passes it over: see above)
            var passed = !on;
            if (rule == 2u && on) {
                let room = bitcast<f32>(atomicLoad(&rule_top)) - clamp(paint.a, 0.0, 1.0);
                var least = min(su.rule_near, 0.0);
                if (room <= su.rule_near && atomicLoad(&rule_all_own) != 0u) {
                    if (all(abs(paint.rgb - su.color.rgb * paint.a) <= vec3<f32>(RULE_OWN))) {
                        least = su.rule_near;
                    }
                }
                passed = !(room > least);
            }
            if (!passed) {
                atomicStore(&rule_need, 1u);
            }
            workgroupBarrier();
            // (the same for every pixel of the tile, all of them having had their say; the wait after is
            // every pixel's whatever it says: in a branch on it, Direct3D's older compiler, FXC, takes
            // the tile's pixels to part ways there and makes no pass at all)
            let need = atomicLoad(&rule_need) != 0u;
            if (need && lane < n) {
                rule_preps[lane] = rule_prep(listed & (RULE_OWN_STAMP - 1u), listed);
            }
            workgroupBarrier();
            if (need && !passed) {
                for (var i = 0u; i < n; i++) {
                    let stamp = rule_preps[i].paint;
                    let bits = bitcast<u32>(stamp.w);
                    if (rule == 2u) {
                        let room = stamp.z - clamp(paint.a, 0.0, 1.0);
                        var least = min(su.rule_near, 0.0);
                        if (room <= su.rule_near && (bits & 1u) != 0u) {
                            if (all(abs(paint.rgb - su.color.rgb * paint.a) <= vec3<f32>(RULE_OWN))) {
                                least = su.rule_near;
                            }
                        }
                        if (!(room > least)) {
                            continue;
                        }
                    }
                    // (as `rule_stamp`: whether its quad reaches the pixel)
                    let at = rule_preps[i].at;
                    let size = rule_preps[i].size;
                    let d = p - at.xy;
                    let q = vec2<f32>(d.x * at.z + d.y * at.w, -d.x * at.w + d.y * at.z) / size.xy;
                    if (abs(q.x) > size.z || abs(q.y) > size.w) {
                        continue;
                    }
                    if (!read) {
                        before = rule_layer_at(px);
                        within = stamp_selected(p);
                        read = true;
                    }
                    let behind = (bits & 2u) != 0u;
                    let painted = rule_paint_batched(i, d, q, within, grain_turn);
                    let laid = select(painted, laid_behind(painted, before), behind);
                    if (rule == 3u) {
                        paint = max(paint, laid);
                        continue;
                    }
                    let cover = laid.a;
                    if (cover <= 0.0) {
                        continue;
                    }
                    if (rule == 0u) {
                        let src = halves(laid);
                        paint = halves(src + paint * (1.0 - src.a));
                        continue;
                    }
                    let a = clamp(paint.a, 0.0, 1.0);
                    var w = 0.0;
                    if (rule == 1u) {
                        w = cover * (1.0 - a);
                    } else {
                        let t = stamp.z;
                        w = select(0.0, cover * (t - a) / max(1.0 - a, 1e-6), t > a);
                    }
                    w = clamp(w, 0.0, 1.0);
                    let stamp_colour = rule_preps[i].colour.rgb;
                    let colour = select(stamp_colour, before.rgb + stamp_colour * (1.0 - before.a), behind);
                    paint = vec4<f32>(colour * w, w) + paint * (1.0 - w);
                }
            }
            workgroupBarrier();
        }
    }
    return paint;
}

// A pixel of a part laid on the stroke as it stands, rounded to half floats here, as they are
// kept: packing leaves the rounding to the GPU's API, and Direct3D rounds otherwise than Vulkan,
// which a stroke built up frame by frame carried on until a sharp edge or a grain cut it into specks
fn rule_plain(px: vec2<i32>, at: vec2<u32>) -> vec4<f32> {
    return halves(rule_laid(textureLoad(rule_before, px, 0), px, at, RULE));
}

// What the plain pass writes for part pixel `at` of tile `tile` (`lane` its place in it), if it
// is on the canvas: worked out with the rest of its tile, or for itself.
fn rule_plain_pixel(at: vec2<u32>, tile: vec2<u32>, lane: u32) -> vec4<f32> {
    let px = rule_pixel(at);
    let on = rule_on_canvas(px);
    var paint = vec4<f32>(0.0);
    if (RULE_BATCHED) {
        paint = halves(rule_laid_batched(rule_shown(px), px, tile, lane, on, RULE));
    } else if (on) {
        paint = rule_plain(px, at);
    }
    return paint;
}

// The plain pass's paint for canvas pixel `px` (part pixel `at` of tile `tile`, `lane` its place
// in it; `on`: on the canvas) laid on the stroke as it stands there, `shown`: as `rule_plain_pixel`,
// the stroke read where the pass writes it (see `cs_stamp_rule_in_place`).
fn rule_plain_from(shown: vec4<f32>, px: vec2<i32>, at: vec2<u32>, tile: vec2<u32>, lane: u32, on: bool) -> vec4<f32> {
    var paint = shown;
    if (RULE_BATCHED) {
        paint = rule_laid_batched(shown, px, tile, lane, on, RULE);
    } else if (on) {
        paint = rule_laid(shown, px, at, RULE);
    }
    return halves(paint);
}

@compute @workgroup_size(16, 16)
fn cs_stamp_rule(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    let at = tile.xy * RULE_TILE + local.xy;
    let paint = rule_plain_pixel(at, tile.xy, lane);
    if (rule_on_canvas(rule_pixel(at))) {
        let o = at.y * RULE_ROW + at.x;
        rule_out[o] = vec2<u32>(pack2x16float(paint.rg), pack2x16float(paint.ba));
    }
    // (one way out, at the end: see blend.wgsl)
    return;
}

// Where the part goes on OpenGL ES, in place of `rule_out`: a texture of half floats, copied into
// the stroke as a texture. There a copy from a buffer into a texture goes through a pixel buffer
// and waits on the CPU for the GPU to write it, part by part: a glaze's frames held the canvas a
// quarter to most of a second on a Mali-G68.
@group(0) @binding(6) var rule_image: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(16, 16)
fn cs_stamp_rule_image(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    let at = tile.xy * RULE_TILE + local.xy;
    let paint = rule_plain_pixel(at, tile.xy, lane);
    if (rule_on_canvas(rule_pixel(at))) {
        textureStore(rule_image, vec2<i32>(at), paint);
    }
    // (one way out, at the end: see blend.wgsl)
    return;
}

// A dual brush's part laid by its rule (its stroke or its second), carried from lot to lot: its
// paint kept beside its half floats in full floats (each channel's bits), so that the next stamps
// go on from the sums the last left, as one lot laid with them would, and from those kept in half
// floats only where a lot of the whole stroke laid again would begin. Laid so, the stroke's end
// lays only what follows what was laid and comes out bit for bit as the whole stroke laid again.
@group(0) @binding(5) var rule_carried: texture_2d<u32>;

// where a part's full floats go in `rule_out`, after its half floats: two words of it a pixel,
// RULE_ROW pixels a row
const RULE_CARRY_AT: u32 = RULE_ROW * RULE_ROW;

// A tile's lots' count is marked (RULE_FRESH) where the part's full floats aren't its own in the
// first of them (none laid there since it was cleared, or since the lot began): its paint is taken
// from its half floats there.
// What a carried part's pixel `px` (part pixel `at`, of tile `tile`) comes to: its half floats,
// then its full floats.
struct RuleCarried {
    halved: vec4<f32>,
    paint: vec4<f32>,
}

fn rule_carried_laid(px: vec2<i32>, at: vec2<u32>, tile: vec2<u32>, lane: u32) -> RuleCarried {
    // (a pixel off the canvas reads its edge's, and is not written)
    let on = rule_on_canvas(px);
    let size = vec2<i32>(textureDimensions(rule_before));
    let read_at = clamp(px, vec2<i32>(0), size - 1);
    let shown = textureLoad(rule_before, read_at, 0);
    let kept = bitcast<vec4<f32>>(textureLoad(rule_carried, read_at, 0));
    return rule_carried_from(shown, kept, px, at, tile, lane, on);
}

// `rule_carried_laid` from the stroke's half floats and the part's full floats as they stand at
// canvas pixel `px`, `shown` and `kept` (`on`: on the canvas).
fn rule_carried_from(
    shown: vec4<f32>,
    kept: vec4<f32>,
    px: vec2<i32>,
    at: vec2<u32>,
    tile: vec2<u32>,
    lane: u32,
    on: bool,
) -> RuleCarried {
    let fresh = (rule_word(5u + 2u * (tile.y * rule_word(2u) + tile.x)) & RULE_FRESH) != 0u;
    // (and as the half floats show it wherever something else drew there since; a GPU that keeps
    // no half floats below their normal range, as an Adreno, shows those as 0)
    let halved_kept = halves(kept);
    let flushed = (abs(halved_kept) < vec4<f32>(6.1035156e-5)) & (shown == vec4<f32>(0.0));
    let start = select(shown, kept, !fresh && all((halved_kept == shown) | flushed));
    var paint = start;
    if (RULE_BATCHED) {
        paint = rule_laid_batched(start, px, tile, lane, on, RULE);
    } else if (on) {
        paint = rule_laid(start, px, at, RULE);
    }
    let halved = halves(paint);
    return RuleCarried(halved, paint);
}

@compute @workgroup_size(16, 16)
fn cs_stamp_rule_carried(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    let at = tile.xy * RULE_TILE + local.xy;
    let px = rule_pixel(at);
    let laid = rule_carried_laid(px, at, tile.xy, lane);
    if (rule_on_canvas(px)) {
        let o = at.y * RULE_ROW + at.x;
        rule_out[o] = vec2<u32>(pack2x16float(laid.halved.rg), pack2x16float(laid.halved.ba));
        let bits = bitcast<vec4<u32>>(laid.paint);
        rule_out[RULE_CARRY_AT + 2u * o] = bits.xy;
        rule_out[RULE_CARRY_AT + 2u * o + 1u] = bits.zw;
    }
    // (one way out, at the end: see blend.wgsl)
    return;
}

// Where a carried part's full floats go on OpenGL ES (see `rule_image`), each channel's bits.
@group(0) @binding(7) var rule_carried_image: texture_storage_2d<rgba32uint, write>;

@compute @workgroup_size(16, 16)
fn cs_stamp_rule_carried_image(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    let at = tile.xy * RULE_TILE + local.xy;
    let px = rule_pixel(at);
    let laid = rule_carried_laid(px, at, tile.xy, lane);
    if (rule_on_canvas(px)) {
        textureStore(rule_image, vec2<i32>(at), laid.halved);
        textureStore(rule_carried_image, vec2<i32>(at), bitcast<vec4<u32>>(laid.paint));
    }
    // (one way out, at the end: see blend.wgsl)
    return;
}

// Where a GPU that reads and writes half floats and full floats' bits in storage textures lays a
// part in place (see `crate::RuleOut::InPlace`): the stroke itself (its part's second, or the mask
// an adjustment is painted on), and a carried part's full floats. Each pixel is read and written by
// its own invocation alone, and written only where it changes: the rest of the part stays as it
// is, as laying it into a buffer and copying all of it over itself left it. Through a buffer, each
// part was written out whole and copied whole into the stroke, a carried part's full floats too:
// 48 bytes a pixel over the hundreds of thousands of pixels a big dual brush's frame goes over
// (its second's tiles mostly full already), a seventh of the GPU's time at a 587 px one's strokes
// on a Legion.
@group(0) @binding(9) var rule_stroke: texture_storage_2d<rgba16float, read_write>;
@group(0) @binding(10) var rule_carried_rw: texture_storage_2d<rgba32uint, read_write>;

// Whether tile `tile` of the part is under any stamp: one under none is left as it is, unread.
fn rule_tile_stamped(tile: vec2<u32>) -> bool {
    return (rule_word(5u + 2u * (tile.y * rule_word(2u) + tile.x)) & (RULE_FRESH - 1u)) != 0u;
}

// The stroke's size, where it is read and written in place.
fn rule_stroke_size() -> vec2<i32> {
    return vec2<i32>(textureDimensions(rule_stroke));
}

@compute @workgroup_size(16, 16)
fn cs_stamp_rule_in_place(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    if (rule_tile_stamped(tile.xy)) {
        let at = tile.xy * RULE_TILE + local.xy;
        let px = rule_pixel(at);
        let size = rule_stroke_size();
        let on = px.x < size.x && px.y < size.y;
        let shown = textureLoad(rule_stroke, clamp(px, vec2<i32>(0), size - 1));
        let paint = rule_plain_from(shown, px, at, tile.xy, lane, on);
        if (on && any(paint != shown)) {
            textureStore(rule_stroke, px, paint);
        }
    }
    // (one way out, at the end: see blend.wgsl)
    return;
}

@compute @workgroup_size(16, 16)
fn cs_stamp_rule_carried_in_place(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    if (rule_tile_stamped(tile.xy)) {
        let at = tile.xy * RULE_TILE + local.xy;
        let px = rule_pixel(at);
        let size = rule_stroke_size();
        let on = px.x < size.x && px.y < size.y;
        let read_at = clamp(px, vec2<i32>(0), size - 1);
        let shown = textureLoad(rule_stroke, read_at);
        let kept_bits = textureLoad(rule_carried_rw, read_at);
        let laid = rule_carried_from(shown, bitcast<vec4<f32>>(kept_bits), px, at, tile.xy, lane, on);
        if (on) {
            if (any(laid.halved != shown)) {
                textureStore(rule_stroke, px, laid.halved);
            }
            let bits = bitcast<vec4<u32>>(laid.paint);
            if (any(bits != kept_bits)) {
                textureStore(rule_carried_rw, px, bits);
            }
        }
    }
    // (one way out, at the end: see blend.wgsl)
    return;
}
