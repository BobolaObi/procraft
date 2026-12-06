@group(2) @binding(0) var outside_pixels: texture_2d_array<f32>;
@group(2) @binding(1) var outside_index: texture_2d<u32>;

fn outside_texel(i: vec2<i32>) -> vec4<f32> {
    if (tu.p.w > 0.5) {
        return vec4<f32>(0.0);
    }
    let at = i & vec2<i32>(-128);
    let key = bitcast<vec2<u32>>(at);
    let size = textureDimensions(outside_index);
    let mask = size.x * size.y - 1u;
    var n = ((key.x >> 7u) * 0x9e3779b1u ^ (key.y >> 7u) * 0x85ebca77u) & mask;
    for (var k = 0u; k <= mask; k += 1u) {
        let entry = textureLoad(outside_index, vec2<i32>(i32(n % size.x), i32(n / size.x)), 0);
        if (entry.w == 0u) {
            break;
        }
        if (all(entry.xy == key)) {
            let origin = vec2<i32>(i32(entry.z & 65535u), i32(entry.z >> 16u));
            return textureLoad(outside_pixels, origin + i - at, i32(entry.w - 1u), 0);
        }
        n = (n + 1u) & mask;
    }
    return vec4<f32>(0.0);
}
