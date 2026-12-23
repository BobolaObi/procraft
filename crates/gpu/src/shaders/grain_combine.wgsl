// How a grain takes a stroke's coverage, after blend.wgsl. The fragment passes take
// grain_combine_flat.wgsl in its place, which gives the same.

// coverage `a` and grain `g` combined by the grain's blend mode `mode`, as deep as `depth`: two
// height-like modes of the grain's own (27: the coverage raised twelvefold, less the grain; 28:
// the same or as much again over the grain's light), normal laying the coverage over the grain,
// and every other mode by the blend mode's own rule. A rise is taken whole, however faint the
// coverage (a stamp's own grain is so; a stroke's laid over it all holds it back with
// `rise_held`), but none stays none, so a mode that lifts nothing doesn't fill a stamp's square.
fn grain_combine(a: f32, g: f32, depth: f32, mode: u32) -> f32 {
    let h = 12.0 * a * depth;
    var r = 0.0;
    if (mode >= TEXTURE_RULES) {
        r = texture_rule(a, g, depth, mode);
    } else if (a <= 0.0) {
        r = 0.0;
    } else if (mode == 27u) {
        r = clamp(h - g, 0.0, 1.0);
    } else if (mode == 28u) {
        r = clamp(max(h * (1.0 - g), clamp(h - g, 0.0, 1.0)), 0.0, 1.0);
    } else {
        var blended = g + a * (1.0 - g);
        if (mode != 0u) {
            blended = clamp(blend_amount(a, g, mode), 0.0, 1.0);
        }
        r = mix(a, blended, depth);
    }
    return r;
}
