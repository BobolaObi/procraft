// `grain_combine` (see grain_combine.wgsl, which says what each mode does) without a branch of its
// own: every way worked out, then the mode's picked. For the passes that lay a pixel's stamps in a
// loop in a fragment shader (wet paint's runs, a stroke's rule): there the Adreno 750's compiler,
// on Vulkan and OpenGL ES alike, got the choice by mode wrong, and the grain was lost, a grained
// stroke coming out solid. The same math, so the same paint, at the cost of the ways not taken.
fn grain_combine(a: f32, g: f32, depth: f32, mode: u32) -> f32 {
    let h = 12.0 * a * depth;
    let blended = select(clamp(blend_amount(a, g, mode), 0.0, 1.0), g + a * (1.0 - g), mode == 0u);
    var r = mix(a, blended, depth);
    r = select(r, clamp(max(h * (1.0 - g), clamp(h - g, 0.0, 1.0)), 0.0, 1.0), mode == 28u);
    r = select(r, clamp(h - g, 0.0, 1.0), mode == 27u);
    r = select(r, 0.0, a <= 0.0);
    return select(r, texture_rule(a, g, depth, mode), mode >= TEXTURE_RULES);
}
