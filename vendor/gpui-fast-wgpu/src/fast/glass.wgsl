// Waffle patch: `gpui::Glass`, drawn by fast/glass.rs. The same shader as the Metal one in shaders.metal, where the
// uniforms are described: a dual Kawase blur, and an edge that bends what's behind it along a quarter circle.
struct GlassUniforms {
    quad: vec4<f32>,
    viewport: vec4<f32>,
    shape: vec4<f32>,
    region: vec4<f32>,
    corner: vec4<f32>,
    bend: vec4<f32>,
    split: vec4<f32>,
    tint: vec4<f32>,
    body: vec4<f32>,
    line: vec4<f32>,
    drop: vec4<f32>,
    edge: vec4<f32>,
    ease: vec4<f32>,
    iris: vec4<f32>,
}

struct GlassLevel {
    source_size: vec2<f32>,
    step: f32,
    offset: f32,
}

@group(1) @binding(0) var<uniform> glass: GlassUniforms;
@group(1) @binding(0) var<uniform> glass_level: GlassLevel;
@group(1) @binding(1) var glass_clear: texture_2d<f32>;
@group(1) @binding(2) var glass_soft: texture_2d<f32>;
@group(1) @binding(3) var glass_sampler: sampler;

struct GlassVarying {
    @builtin(position) position: vec4<f32>,
}

@vertex
fn vs_glass_cover(@builtin(vertex_index) vertex_id: u32) -> GlassVarying {
    var out = GlassVarying();
    out.position = vec4<f32>(select(-1.0, 3.0, vertex_id == 1u), select(-1.0, 3.0, vertex_id == 2u), 0.0, 1.0);
    return out;
}

fn glass_tap(at: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(glass_clear, glass_sampler, at / glass_level.source_size, 0.0);
}

@fragment
fn glass_down(input: GlassVarying) -> @location(0) vec4<f32> {
    let c = input.position.xy * glass_level.step;
    let o = glass_level.offset;
    var sum = 4.0 * glass_tap(c);
    sum += glass_tap(c + vec2<f32>(-o, -o)) + glass_tap(c + vec2<f32>(o, -o));
    sum += glass_tap(c + vec2<f32>(-o, o)) + glass_tap(c + vec2<f32>(o, o));
    return sum / 8.0;
}

@fragment
fn glass_up(input: GlassVarying) -> @location(0) vec4<f32> {
    let c = input.position.xy * glass_level.step;
    let o = glass_level.offset;
    var sum = glass_tap(c + vec2<f32>(-2.0 * o, 0.0)) + glass_tap(c + vec2<f32>(2.0 * o, 0.0));
    sum += glass_tap(c + vec2<f32>(0.0, -2.0 * o)) + glass_tap(c + vec2<f32>(0.0, 2.0 * o));
    sum += 2.0 * (glass_tap(c + vec2<f32>(-o, -o)) + glass_tap(c + vec2<f32>(o, -o)));
    sum += 2.0 * (glass_tap(c + vec2<f32>(-o, o)) + glass_tap(c + vec2<f32>(o, o)));
    return sum / 12.0;
}

@fragment
fn glass_present(input: GlassVarying) -> @location(0) vec4<f32> {
    return textureLoad(glass_clear, vec2<i32>(input.position.xy), 0);
}

@vertex
fn vs_glass(@builtin(vertex_index) vertex_id: u32) -> GlassVarying {
    let at = vec2<f32>(
        select(glass.quad.x, glass.quad.z, (vertex_id & 1u) != 0u),
        select(glass.quad.y, glass.quad.w, (vertex_id & 2u) != 0u));
    var out = GlassVarying();
    out.position = vec4<f32>(at / glass.viewport.xy * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    return out;
}

// The distance to the edge, negative inside, and the way straight out from it.
fn glass_edge(at: vec2<f32>) -> vec3<f32> {
    let half_size = glass.shape.zw;
    let n = glass.corner.y;
    let r = min(glass.corner.x, min(half_size.x, half_size.y));
    let from_centre = at - glass.shape.xy;
    let way = select(vec2<f32>(1.0), vec2<f32>(-1.0), from_centre < vec2<f32>(0.0));
    let q = abs(from_centre) - half_size + r;
    if (q.x <= 0.0 || q.y <= 0.0) {
        return select(vec3<f32>(q.y - r, 0.0, way.y), vec3<f32>(q.x - r, way.x, 0.0), q.x > q.y);
    }
    let v = max(q / max(r, 1e-3), vec2<f32>(1e-6));
    let sum = pow(v.x, n) + pow(v.y, n);
    // First-order distance: the value over its slope, so the band is as wide in the corners as along the sides.
    let g = pow(v, vec2<f32>(n - 1.0)) * pow(sum, 1.0 / n - 1.0);
    let slope = max(length(g), 1e-3);
    return vec3<f32>((pow(sum, 1.0 / n) - 1.0) * r / slope, way * g / slope);
}

// 1 at the edge, 0 from `height` inward, along a quarter circle.
fn glass_dome(depth: f32, height: f32) -> f32 {
    let s = 1.0 - saturate(depth / max(height, 1e-3));
    return 1.0 - sqrt(max(1.0 - s * s, 0.0));
}

// What's behind, blurred by `frost`. Where the window itself is clear there is nothing to read: the tint stands in.
fn glass_seen(at: vec2<f32>, frost: f32) -> vec3<f32> {
    let uv = (at - glass.region.xy) / glass.region.zw;
    let color = mix(textureSampleLevel(glass_clear, glass_sampler, uv, 0.0), textureSampleLevel(glass_soft, glass_sampler, uv, 0.0), frost);
    return color.rgb + (1.0 - color.a) * glass.tint.rgb;
}

// Rises like `x` and levels off under `limit`.
fn glass_under(x: f32, limit: f32) -> f32 {
    let r = x / max(limit, 1e-4);
    return x / sqrt(1.0 + r * r);
}

// Brings luminance inside the range and leaves the hue: bright turns deep, dark turns pale, never grey.
fn glass_toned(color: vec3<f32>, range: vec2<f32>) -> vec3<f32> {
    var c = select(pow(max((color + 0.055) / 1.055, vec3<f32>(1e-6)), vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
    let l = dot(c, GRAYSCALE_FACTORS);
    if (range.y < 1.0) {
        c *= glass_under(l, range.y) / max(l, 1e-4);
    }
    if (range.x > 0.0) {
        let gap = 1.0 - l;
        c = 1.0 - (1.0 - c) * glass_under(gap, 1.0 - range.x) / max(gap, 1e-4);
    }
    c = saturate(c);
    return select(1.055 * pow(max(c, vec3<f32>(1e-6)), vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_glass(input: GlassVarying) -> @location(0) vec4<f32> {
    let p = input.position.xy;
    let edge = glass_edge(p);
    let d = edge.x;
    let n = edge.yz;
    let coverage = saturate(0.5 - d);
    let along = dot(n, glass.line.zw);
    let facing = along * along;
    // The shadow and the dark line are drawn only outside: under the glass they would show through it.
    var shade = 0.0;
    if (coverage < 1.0) {
        let fall = max(glass_edge(p - vec2<f32>(0.0, glass.drop.x)).x, 0.0) / max(glass.drop.y, 1e-3);
        var hairline = mix(glass.edge.y, glass.body.w, facing) * saturate(glass.edge.z - d + 0.5);
        if (hairline > 0.0) {
            hairline *= 1.0 - glass.ease.y * dot(glass_seen(p, 0.0), GRAYSCALE_FACTORS);
        }
        shade = max(glass.drop.z * exp(-0.5 * fall * fall), hairline) * (1.0 - coverage);
    }
    var color = vec3<f32>(0.0);
    var body = 1.0;
    if (coverage > 0.0) {
        let depth = max(-d, 0.0);
        let at = p + n * glass.bend.y * glass_dome(depth, glass.bend.x);
        let turn = vec2<f32>(cos(glass.split.w), sin(glass.split.w));
        let fan = vec2<f32>(n.x * turn.x - n.y * turn.y, n.x * turn.y + n.y * turn.x) * glass.split.y * glass_dome(depth, glass.split.z);
        let frost = mix(glass.corner.w, glass.corner.z, saturate(depth / max(glass.bend.x, 1e-3)));
        color = glass_seen(at, frost);
        // Further in than either effect goes there is nothing to add.
        if (glass.split.y != 0.0 && depth < glass.split.z) {
            color.r = glass_seen(at + fan, frost).r;
            color.b = glass_seen(at - fan, frost).b;
        }
        let mirrored = glass.split.x * saturate(1.0 - depth / glass.viewport.w);
        if (mirrored > 0.0) {
            color = mix(color, glass_seen(p + n * glass.bend.w * glass_dome(depth, glass.bend.z), 1.0), mirrored);
        }
        color = saturate(mix(vec3<f32>(dot(color, GRAYSCALE_FACTORS)), color, glass.body.x));
        color = glass_toned(mix(color, glass.tint.rgb, glass.tint.a), glass.body.yz);
        // Over nothing it can read (a native view under this layer) the glass lets that show through its tint.
        body = mix(glass.ease.z, 1.0, textureSampleLevel(glass_soft, glass_sampler, (at - glass.region.xy) / glass.region.zw, 0.0).a);
        color *= body;
        // Edges across the light catch it in a line that thins inward.
        let lit = glass.line.x * mix(1.0, glass.edge.x, saturate(depth / max(glass.line.y, 1e-3))) * saturate(glass.line.y - depth + 0.5);
        let inner = glass.edge.w * exp(-depth / max(glass.drop.w, 1e-3));
        let bright = dot(color, GRAYSCALE_FACTORS);
        color = saturate(color + (lit * mix(glass.ease.w, 1.0, facing) + inner * facing) * (1.0 - glass.ease.x * bright));
        if (glass.iris.x > 0.0) {
            // The dark line outside, seen again inside and parted into its colours: blue goes deepest on one diagonal, red on the other.
            let slant = 2.0 * n.x * n.y;
            let parted = 0.5 + 0.5 * slant * vec3<f32>(-1.0, 0.0, 1.0);
            let off = (depth - glass.iris.y * parted) / max(glass.iris.z, 1e-3);
            let strength = glass.iris.x * abs(slant) * (1.0 - 0.45 * facing) * (1.0 - glass.ease.y * bright);
            color *= 1.0 - strength * parted * parted * exp(-0.5 * off * off);
        }
    }
    return vec4<f32>(color * coverage, coverage * body + shade) * glass.viewport.z;
}
