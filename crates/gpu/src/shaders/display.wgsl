// The composited canvas onto the window: a quad placed by the view (move, zoom, rotate).

struct DisplayUniform {
    // the map from the canvas's 0..1 coordinates to clip space: (a, b, c, d) ...
    m0: vec4<f32>,
    // ... (e, f), then 1 when the target encodes sRGB itself, then 1 to show the colours through
    // the look below
    m1: vec4<f32>,
    // the canvas's colours to the target's, in linear light: three rows, c0.w 1 to apply them
    c0: vec4<f32>,
    c1: vec4<f32>,
    c2: vec4<f32>,
    // how far the quad reaches past the canvas's sides (its 0..1 across and down), then 1 to
    // smooth the edge over that; all 0 for a quad drawn exactly
    edge: vec4<f32>,
    // a look the colours go through, in linear light (the display only): rows red, green and
    // blue, each three weights and what is added
    l0: vec4<f32>,
    l1: vec4<f32>,
    l2: vec4<f32>,
}

@group(0) @binding(0) var composite: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(1) @binding(0) var<uniform> du: DisplayUniform;

// a colour table taking the canvas's colours to the target's (the display only): red along z,
// green along y, blue along x; c1.w 1 to use it
@group(2) @binding(0) var lut: texture_3d<f32>;
@group(2) @binding(1) var lut_smp: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_display(@builtin(vertex_index) vi: u32) -> Out {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    // pushed out past each side as far as the edge is smoothed (not at all for a quad drawn exactly)
    let uv = corners[vi % 6u] * (1.0 + 2.0 * du.edge.xy) - du.edge.xy;
    var o: Out;
    o.pos = vec4<f32>(du.m0.x * uv.x + du.m0.z * uv.y + du.m1.x, du.m0.y * uv.x + du.m0.w * uv.y + du.m1.y, 0.0, 1.0);
    o.uv = uv;
    return o;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

// How much of the target pixel at `uv` the canvas covers, by how far in from each side its middle
// is (in target pixels): a turned canvas's sides show no steps. The canvas's 0..1 a target pixel
// spans across and down come with the quad (du.edge.xy: the view's map is the same all over it),
// not from the shader's derivatives, and the composite is read at its one level, not by them: on
// a PowerVR B-Series phone's Vulkan the canvas drew nothing at all, where it was the only shader
// that took either, and everything else drew.
fn edge_cover(uv: vec2<f32>) -> f32 {
    if (du.edge.z <= 0.5) {
        return 1.0;
    }
    let inside = min(uv, vec2<f32>(1.0) - uv) / max(du.edge.xy, vec2<f32>(1e-9));
    let covered = clamp(inside + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
    return covered.x * covered.y;
}

@fragment
fn fs_display(i: Out) -> @location(0) vec4<f32> {
    let duv_x = dpdx(i.uv);
    let duv_y = dpdy(i.uv);
    let tex_size = vec2<f32>(textureDimensions(composite));
    let span = max(length(duv_x * tex_size), length(duv_y * tex_size));
    var c = textureSample(composite, smp, i.uv);
    // When zoomed out (more than ~1.25 canvas texels per screen pixel), average multiple bilinear
    // taps across the pixel's footprint so downsampling does not alias or shimmer.
    if (du.edge.z > 0.5 && span > 1.25) {
        if (span <= 2.5) {
            var sum = vec4<f32>(0.0);
            for (var y = 0; y < 2; y++) {
                for (var x = 0; x < 2; x++) {
                    let o = (vec2<f32>(f32(x), f32(y)) - 0.5) * 0.5;
                    sum += textureSampleLevel(composite, smp, i.uv + o.x * duv_x + o.y * duv_y, 0.0);
                }
            }
            c = sum / 4.0;
        } else {
            var sum = vec4<f32>(0.0);
            for (var y = 0; y < 4; y++) {
                for (var x = 0; x < 4; x++) {
                    let o = (vec2<f32>(f32(x), f32(y)) - 1.5) / 4.0;
                    sum += textureSampleLevel(composite, smp, i.uv + o.x * duv_x + o.y * duv_y, 0.0);
                }
            }
            c = sum / 16.0;
        }
    }
    return shown(c) * edge_cover(i.uv);
}

// The same through a colour table (bound only for a canvas shown through one).
@fragment
fn fs_display_table(i: Out) -> @location(0) vec4<f32> {
    return shown_table(textureSampleLevel(composite, smp, i.uv, 0.0)) * edge_cover(i.uv);
}

// ---- a line round the canvas, just outside its edge ------------------------------------------
// The quad reaches past each side as far as the line goes (du.edge); the line's colour (sRGB) and
// width in target pixels are in du.l0.

@fragment
fn fs_border(i: Out) -> @location(0) vec4<f32> {
    // how far in from each side this pixel's middle is, in target pixels (negative outside): the
    // quad's reach (du.edge.xy) is the line's width and a pixel more, in the canvas's 0..1
    let pixel = du.edge.xy / (du.l0.w + 1.0);
    let inside = min(i.uv, vec2<f32>(1.0) - i.uv) / max(pixel, vec2<f32>(1e-9));
    // how far out of the canvas it is (its corners square, as two lines crossing)
    let out = max(-inside.x, -inside.y);
    // the share of the pixel in the band from the edge out to the line's width
    let w = du.l0.w;
    let cover = clamp(out + 0.5, 0.0, 1.0) - clamp(out - w + 0.5, 0.0, 1.0);
    if (cover <= 0.0) {
        discard;
    }
    var rgb = du.l0.rgb;
    if (du.m1.z > 0.5) {
        rgb = srgb_to_linear(rgb);
    }
    return vec4<f32>(rgb * cover, cover);
}

// a canvas colour (premultiplied) as the target shows it, without a colour table (see
// `shown_table`)
fn shown(c: vec4<f32>) -> vec4<f32> {
    // see-through parts (a hidden background) show what is drawn behind the canvas, the surround
    if (c.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    return encoded(looked(c.rgb / c.a), c.a);
}

// a canvas colour (premultiplied) as the target shows it, through the bound colour table where
// the uniform says (c1.w 1)
fn shown_table(c: vec4<f32>) -> vec4<f32> {
    if (c.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    var rgb = looked(c.rgb / c.a);
    if (du.c1.w > 0.5) {
        // between the table's first and last points' centres
        let n = f32(textureDimensions(lut).x);
        let at = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * ((n - 1.0) / n) + 0.5 / n;
        rgb = textureSampleLevel(lut, lut_smp, at.zyx, 0.0).rgb;
    }
    return encoded(rgb, c.a);
}

// a colour (sRGB, `a` its alpha) premultiplied as the target takes it
fn encoded(c: vec3<f32>, a: f32) -> vec4<f32> {
    var rgb = c;
    if (du.m1.z > 0.5) {
        rgb = srgb_to_linear(rgb);
    }
    return vec4<f32>(rgb * a, a);
}

// a colour (sRGB, not premultiplied) through the look and into the target's colour space, as
// the uniform says
fn looked(c: vec3<f32>) -> vec3<f32> {
    var rgb = c;
    // through the look (perceptual greys, say: each colour as the grey of its luminance, as a
    // soft proof to a grey profile shows it), on linear light, clipped
    if (du.m1.w > 0.5) {
        let lin = srgb_to_linear(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
        let through = vec3<f32>(
            dot(du.l0.xyz, lin) + du.l0.w,
            dot(du.l1.xyz, lin) + du.l1.w,
            dot(du.l2.xyz, lin) + du.l2.w,
        );
        rgb = linear_to_srgb(clamp(through, vec3<f32>(0.0), vec3<f32>(1.0)));
    }
    // into the target's colour space (another profile's primaries), clipped to it
    if (du.c0.w > 0.5) {
        let lin = srgb_to_linear(rgb);
        let moved = vec3<f32>(dot(du.c0.xyz, lin), dot(du.c1.xyz, lin), dot(du.c2.xyz, lin));
        rgb = linear_to_srgb(clamp(moved, vec3<f32>(0.0), vec3<f32>(1.0)));
    }
    return rgb;
}

// ---- a veil: part of the canvas as it was, over it but for a hole ---------------------------
// The texture bound as `composite` is the veil's picture, and du maps its 0..1 to clip space.

struct VeilUniform {
    // the veil's rectangle on the canvas: left, top, width, height (canvas pixels)
    rect: vec4<f32>,
    // the colour round the canvas as the target takes it, for the picture's see-through parts;
    // then how many points the hole's outline has
    surround: vec4<f32>,
    // the hole's outline in canvas pixels, two points an entry
    points: array<vec4<f32>, 32>,
    // how each of the 64 x 64 cells across the rectangle is drawn, two bits a cell row by row
    // (16 a word): 0 wholly in the hole (not drawn), 1 wholly veiled, 2 its pixels tested
    cells: array<vec4<u32>, 64>,
}

@group(3) @binding(0) var<uniform> vu: VeilUniform;

const VEIL_GRID: u32 = 64u;

fn hole_point(k: u32) -> vec2<f32> {
    let e = vu.points[k / 2u];
    return select(e.xy, e.zw, (k & 1u) == 1u);
}

// how cell `i` is drawn
fn veil_cell(i: u32) -> u32 {
    let word = vu.cells[i / 64u][(i / 16u) % 4u];
    return (word >> ((i % 16u) * 2u)) & 3u;
}

struct VeilOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) cell: u32,
}

// one cell of the veil's rectangle an instance (one wholly in the hole drawn as nothing)
@vertex
fn vs_veil(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VeilOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let cell = veil_cell(ii);
    let corner = select(corners[vi % 6u], vec2<f32>(0.0), cell == 0u);
    let uv = (vec2<f32>(f32(ii % VEIL_GRID), f32(ii / VEIL_GRID)) + corner) / f32(VEIL_GRID);
    var o: VeilOut;
    o.pos = vec4<f32>(du.m0.x * uv.x + du.m0.z * uv.y + du.m1.x, du.m0.y * uv.x + du.m0.w * uv.y + du.m1.y, 0.0, 1.0);
    o.uv = uv;
    o.cell = cell;
    return o;
}

@fragment
fn fs_veil(i: VeilOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(composite, smp, i.uv, 0.0);
    let p = vu.rect.xy + i.uv * vu.rect.zw;
    // the canvas pixels a target pixel spans (du.edge.w, as the view's map gives them; not by the
    // shader's derivatives, as the canvas's own): the hole's edge is smoothed over one target pixel
    let across = max(du.edge.w, 1e-4);
    let n = min(u32(vu.surround.w), 64u);
    // how much of this pixel is outside the hole: all of it in a cell wholly veiled, else as
    // far as it is from the hole's edge, which side of it
    var cover = 1.0;
    if (i.cell == 2u && n >= 3u) {
        var inside = false;
        var near = 1e9;
        for (var k = 0u; k < n; k++) {
            let a = hole_point(k);
            let b = hole_point((k + 1u) % n);
            if ((a.y > p.y) != (b.y > p.y)) {
                let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
                if (p.x < x) {
                    inside = !inside;
                }
            }
            let ab = b - a;
            let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-12), 0.0, 1.0);
            near = min(near, length(p - a - ab * t));
        }
        cover = clamp(select(near, -near, inside) / across + 0.5, 0.0, 1.0);
    }
    if (cover <= 0.0) {
        return vec4<f32>(0.0);
    }
    let s = shown_table(c);
    // where the picture is see-through, what was round the canvas showed through it
    let rgb = s.rgb + vu.surround.rgb * (1.0 - s.a);
    return vec4<f32>(rgb * cover, cover);
}

// ---- thumbnails: part of a layer box-filtered down to the target ----------------------------
// du.m0 = (target width, target height, source pixels per target pixel in x, in y)
// du.m1 = the part: (left, top, width, height) in 0..1 of the layer

@vertex
fn vs_thumb(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_thumb(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = du.m1.xy + pos.xy / du.m0.xy * du.m1.zw;
    // one to one: the pixel itself
    if (du.m0.z <= 1.0 && du.m0.w <= 1.0) {
        return textureSampleLevel(composite, smp, uv, 0.0);
    }
    // a 4×4 grid of bilinear taps across the source pixels this pixel covers
    let step = du.m1.zw / du.m0.xy / 4.0;
    var sum = vec4<f32>(0.0);
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            let offset = (vec2<f32>(f32(i), f32(j)) - 1.5) * step;
            sum += textureSampleLevel(composite, smp, uv + offset, 0.0);
        }
    }
    return sum / 16.0;
}
