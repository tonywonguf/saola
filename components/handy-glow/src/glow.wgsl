// The glow, drawn on the GPU. One full-screen triangle; each pixel works out
// its own color from its distance to the nearest screen edge.

struct Params {
    size: vec2<f32>,   // surface size in pixels
    time: f32,         // seconds since start
    level: f32,        // 0 = hidden, 1 = fully shown (fades in and out)
    depth: f32,        // glow depth into the screen, in pixels
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var<uniform> p: Params;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // A triangle that covers the whole screen.
    let x = f32(i32(i) / 2) * 4.0 - 1.0;
    let y = f32(i32(i) % 2) * 4.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

const TAU: f32 = 6.2831853;

fn palette(t: f32) -> vec3<f32> {
    // Apple-Intelligence-like colors, blended in a loop.
    var c = array<vec3<f32>, 5>(
        vec3<f32>(0.20, 0.55, 1.00),
        vec3<f32>(0.55, 0.35, 1.00),
        vec3<f32>(0.95, 0.35, 0.80),
        vec3<f32>(1.00, 0.55, 0.35),
        vec3<f32>(0.30, 0.85, 1.00),
    );
    let x = fract(t) * 5.0;
    let i = i32(floor(x));
    let f = smoothstep(0.0, 1.0, x - floor(x));
    return mix(c[i], c[(i + 1) % 5], f);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let w = p.size.x;
    let h = p.size.y;
    let x = pos.x;
    let y = pos.y;
    let d = min(min(x, y), min(w - x, h - y));
    // Pixels far from every edge stay clear.
    if (d > p.depth * 2.0) {
        return vec4<f32>(0.0);
    }
    // Position around the screen edge, 0..1, clockwise from the top-left.
    let per = 2.0 * (w + h);
    var s: f32;
    if (d == y) {
        s = x / per;
    } else if (d == w - x) {
        s = (w + y) / per;
    } else if (d == h - y) {
        s = (w + h + (w - x)) / per;
    } else {
        s = (2.0 * w + h + (h - y)) / per;
    }
    let t = p.time;
    // The wobble: two waves that travel around the edge in opposite directions.
    let wob = 1.0 + 0.35 * sin(TAU * (3.0 * s - 0.55 * t))
                  + 0.25 * sin(TAU * (5.0 * s + 0.9 * t));
    let breathe = 0.85 + 0.15 * sin(TAU * 0.7 * t);
    let depth = p.depth * wob * breathe * (0.6 + 0.4 * p.level);
    let k = d / max(depth, 1.0);
    let a = p.level * 0.95 * exp(-4.5 * k) * (1.0 - smoothstep(0.6, 1.0, k));
    let rgb = palette(s - 0.12 * t);
    // Premultiplied alpha, as the compositor expects.
    return vec4<f32>(rgb * a, a);
}
