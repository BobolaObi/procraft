// Stamps laid by their stroke's rule pixel by pixel, where drawing them "over" or keeping the
// strongest can't follow it: a stroke building up gradually (each stamp adds its cover of what
// is left, squared) and one building up towards its transfer, never past it and never back.
// Each pixel goes through the stamps over its tile in order, as its own paint stands after each,
// and is written once. Appended to stamp.wgsl, whose stamp_paint shades each stamp as the
// fragment shader does; then the pass that runs it (stamp_rule_compute.wgsl, or on a GPU without
// compute passes stamp_rule_frag.wgsl, which lays every stroke so), with where the stamps and the
// tiles are read from: `rule_float` and `rule_word`, and the layer as it was before the stroke:
// `rule_layer_at`.

const RULE_TILE: u32 = 16u;
const RULE_ROW: u32 = 1024u;
// floats a stamp instance takes (see the canvas's StampInstance)
const RULE_STAMP_FLOATS: u32 = 28u;

// what the fragment shader is given for stamp `k` at canvas point `p`, if its quad reaches it
fn rule_stamp(k: u32, p: vec2<f32>, out: ptr<function, StampOut>) -> bool {
    let b = k * RULE_STAMP_FLOATS;
    let center = vec2<f32>(rule_float(b), rule_float(b + 1u));
    let radius = rule_float(b + 2u);
    let angle = rule_float(b + 4u);
    let roundness = rule_float(b + 5u);
    let r = max(radius, select(0.25, 0.01, su.shape >= 0));
    let half = vec2<f32>(r, max(r * roundness, 1e-3));
    let d = p - center;
    let c = cos(angle);
    let s = sin(angle);
    let q = vec2<f32>(d.x * c + d.y * s, -d.x * s + d.y * c) / half;
    // the quad, a pixel to spare past the stamp (the round tip: its picture's square, as vs_stamp)
    let apron = select(vec2<f32>(1.0), round_apron(half), su.shape < 0 && su.shape_sharp == 0u);
    let reach = (half + apron) / half;
    let inside = !(abs(q.x) > reach.x || abs(q.y) > reach.y);
    if (inside) {
        let grain_offset = vec2<f32>(rule_float(b + 6u), rule_float(b + 7u));
        let flip = vec2<f32>(rule_float(b + 8u), rule_float(b + 9u));
        let tint = vec4<f32>(rule_float(b + 10u), rule_float(b + 11u), rule_float(b + 12u), rule_float(b + 13u));
        let look = vec4<f32>(rule_float(b + 14u), rule_float(b + 15u), rule_float(b + 16u), rule_float(b + 17u));
        let more = vec4<f32>(rule_float(b + 18u), rule_float(b + 19u), rule_float(b + 20u), rule_float(b + 21u));
        let turn = rule_float(b + 23u);
        (*out).pos = vec4<f32>(p, 0.0, 1.0);
        (*out).q = q;
        (*out).radius = r;
        (*out).alpha = rule_float(b + 3u);
        (*out).grain_at = grain_read(grain_offset, d, turn, look.y);
        (*out).fill = flip * half / (half + QUAD_REACH);
        (*out).color = mix(tinted(su.color.rgb, tint, rule_float(b + 22u)), su.secondary.rgb, look.z);
        (*out).look = look;
        (*out).grain_press = more.x;
        (*out).grain_bleed = more.y;
        (*out).transfer = more.z;
        let tip = rule_float(b + 24u);
        (*out).layer = su.shape + tip_of(tip);
        (*out).behind = select(0u, 1u, tip < 0.0);
        (*out).finish = vec3<f32>(rule_float(b + 25u), rule_float(b + 26u), rule_float(b + 27u));
    }
    return inside;
}

// `x` rounded to the nearest half float (ties to even), kept in a float: worked out on its bits,
// so that no compiler takes a round trip through half floats for one that changes nothing
fn to_half(x: f32) -> f32 {
    var h = 0.0;
    if (abs(x) < 6.1035156e-5) {
        // below half floats' normal range: their step there
        h = round(x * 16777216.0) / 16777216.0;
    } else {
        let b = bitcast<u32>(x);
        let kept = b + 4095u + ((b >> 13u) & 1u);
        h = bitcast<f32>(kept & 0xffffe000u);
    }
    return h;
}

// How far each channel of a pixel may be from the stroke's colour at its cover and still count as
// in that colour (see `rule_laid`): what half floats keep of it from lot to lot.
const RULE_OWN: f32 = 0.0009765625;
// Set in a stamp's place in a tile's list: the stamp paints the stroke's own colour and nothing
// else (see the canvas's `rule_tiles`).
const RULE_OWN_STAMP: u32 = 0x80000000u;
// Set in a tile's lots' count: a carried part's paint is taken from its half floats there (see
// `rule_carried_from` in stamp_rule_compute.wgsl).
const RULE_FRESH: u32 = 0x80000000u;

// `c` rounded to half floats
fn halves(c: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(to_half(c.r), to_half(c.g), to_half(c.b), to_half(c.a));
}

// The paint at canvas pixel `px`, part pixel `at`, once the stamps over its tile are laid on
// `paint` by the part's `rule` (1: gradual, 2: towards the transfer; where every stroke is laid
// so, 0: over, 3: the strongest). A compute pass takes the rule as a constant, one pass made for
// each (see stamp_rule_compute.wgsl), so that its choice is made as the pass is compiled and not
// stamp by stamp: read from the part's list inside the loop, the Adreno 750's compiler (Vulkan and
// OpenGL ES alike) got it wrong, a stroke going towards its transfer laid as the strongest and a
// gradual one fainter or stronger by turns, in the plain pass and the carried one each its own way.
//
// A stroke laid towards its transfer leaves a pixel that has reached a stamp's transfer as it is,
// so such a stamp is passed over there unread (its shape, its grain, all it is given). A stamp in
// the stroke's own colour (RULE_OWN_STAMP) over a pixel in it too is passed over as well where it
// could raise the pixel by no more than `su.rule_near`: each stamp laid takes a pixel its cover of
// the way to its transfer, so under the hundreds of stamps a big brush lays over each pixel (its
// second's too) it is there, as near as half floats tell, after the first few dozen, and reading
// the rest was most of the brush's work. Passed over so, a pixel is never more than
// `su.rule_near` below what laying every stamp leaves; and what is passed over goes by the pixel
// and the stamp alone, so a stroke laid frame by frame still comes out as laid whole again.
fn rule_laid(paint_in: vec4<f32>, px: vec2<i32>, at: vec2<u32>, rule: u32) -> vec4<f32> {
    let tile = at / RULE_TILE;
    let across = rule_word(2u);
    let entry = 4u + 2u * (tile.y * across + tile.x);
    var next = rule_word(entry);
    let lots = rule_word(entry + 1u) & (RULE_FRESH - 1u);
    var paint = paint_in;
    let p = vec2<f32>(px) + 0.5;
    // the layer here as it was before the stroke, which stamps laid behind lay over their colour, and
    // how much of the pixel is selected, the same for each stamp: read as the first stamp reaches
    // the pixel (one every stamp passes over, as most of a big dual brush's second's are, reads
    // neither)
    var before = vec4<f32>(0.0);
    var within = 0.0;
    var read = false;
    var stamp: StampOut;
    for (var l = 0u; l < lots; l++) {
        // a lot of the tile's stamps: how many, what they all come to (see the canvas's `stamp_top`:
        // the highest of their transfers, and RULE_OWN_STAMP where not all are in the stroke's own
        // colour), and they; the last lot's paint rounded as it ends, as between two passes
        let count = rule_word(next);
        let top = rule_word(next + 1u);
        let first = next + 2u;
        next = first + count;
        if (l > 0u) {
            paint = halves(paint);
        }
        for (var j = 0u; j < count; j++) {
            if (rule == 2u) {
                // a pixel past the highest transfer of them all passes over each of those left (as
                // below): told of all at once, it is done with the lot
                let room = bitcast<f32>(top & (RULE_OWN_STAMP - 1u)) - clamp(paint.a, 0.0, 1.0);
                var least = min(su.rule_near, 0.0);
                if (room <= su.rule_near && top < RULE_OWN_STAMP) {
                    if (all(abs(paint.rgb - su.color.rgb * paint.a) <= vec3<f32>(RULE_OWN))) {
                        least = su.rule_near;
                    }
                }
                if (!(room > least)) {
                    break;
                }
            }
            let listed = rule_word(first + j);
            let k = listed & (RULE_OWN_STAMP - 1u);
            if (rule == 2u) {
                // (its transfer, as the stamp is given it: see `rule_stamp`)
                let room = clamp(rule_float(k * RULE_STAMP_FLOATS + 20u), 0.0, 1.0) - clamp(paint.a, 0.0, 1.0);
                // the least room a stamp is read for (below -1: every stamp is read)
                var least = min(su.rule_near, 0.0);
                if (room <= su.rule_near && listed >= RULE_OWN_STAMP) {
                    if (all(abs(paint.rgb - su.color.rgb * paint.a) <= vec3<f32>(RULE_OWN))) {
                        least = su.rule_near;
                    }
                }
                if (!(room > least)) {
                    continue;
                }
            }
            if (!rule_stamp(k, p, &stamp)) {
                continue;
            }
            if (!read) {
                before = rule_layer_at(px);
                within = stamp_selected(p);
                read = true;
            }
            let behind = stamp.behind == 1u;
            let painted = stamp_paint_within(stamp, within);
            let laid = select(painted, laid_behind(painted, before), behind);
            if (rule == 3u) {
                // the strongest of each, as a blend by max keeps it
                paint = max(paint, laid);
                continue;
            }
            let cover = laid.a;
            if (cover <= 0.0) {
                continue;
            }
            if (rule == 0u) {
                // over, as a blend of premultiplied paint lays it into half floats, stamp by stamp (so
                // that a stroke comes out the same however its stamps are cut into passes)
                let src = halves(laid);
                paint = halves(src + paint * (1.0 - src.a));
                continue;
            }
            let a = clamp(paint.a, 0.0, 1.0);
            // how far towards the stamp's colour the pixel goes, drawn "over": what the rule adds,
            // over what was left
            var w = 0.0;
            if (rule == 1u) {
                // its cover of what is left, squared
                w = cover * (1.0 - a);
            } else {
                // towards its transfer by its cover, never past it, and never back from what is there
                let t = clamp(stamp.transfer, 0.0, 1.0);
                w = select(0.0, cover * (t - a) / max(1.0 - a, 1e-6), t > a);
            }
            w = clamp(w, 0.0, 1.0);
            // (laid behind: what the layer held there before the stroke over its colour)
            let colour = select(stamp.color, before.rgb + stamp.color * (1.0 - before.a), behind);
            paint = vec4<f32>(colour * w, w) + paint * (1.0 - w);
        }
    }
    return paint;
}
