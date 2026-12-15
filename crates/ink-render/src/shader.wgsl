// Zeichnet tessellierte Striche. Positionen in Seitenkoordinaten (pt).

struct View {
    // Seite → Canvas-Punkte: local = pos * zoom + origin
    origin: vec2<f32>,
    zoom: f32,
    // 1.0, wenn das Ziel ein sRGB-Framebuffer ist (Farben dann linearisieren).
    srgb_target: f32,
    // Größe der Zeichenfläche in Punkten.
    canvas_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> view: View;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) grain: f32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) page_pos: vec2<f32>,
    @location(2) grain: f32,
};

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let local = in.pos * view.zoom + view.origin;
    let ndc = vec2<f32>(local.x / view.canvas_size.x * 2.0 - 1.0, 1.0 - local.y / view.canvas_size.y * 2.0);
    var out: VsOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    var c = in.color;
    if (view.srgb_target > 0.5 && c.a > 0.0) {
        // Farben liegen vormultipliziert im Gamma-Raum vor.
        c = vec4<f32>(to_linear(c.rgb / c.a) * c.a, c.a);
    }
    out.color = c;
    out.page_pos = in.pos;
    out.grain = in.grain;
    return out;
}

// Ganzzahliger Hash → [0, 1).
fn hash(p: vec2<f32>) -> f32 {
    let q = vec2<u32>(vec2<i32>(floor(p)) + vec2<i32>(65536));
    var h = q.x * 1664525u + q.y * 1013904223u;
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    h = h ^ (h >> 16u);
    return f32(h & 0xFFFFFFu) / 16777216.0;
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2<f32>(1.0, 0.0));
    let c = hash(i + vec2<f32>(0.0, 1.0));
    let d = hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.grain > 0.0) {
        // Bleistift: Papierkörnung in Seitenkoordinaten, daher ohne Überlappungsartefakte.
        let raw = 0.65 * value_noise(in.page_pos * 1.3) + 0.35 * value_noise(in.page_pos * 4.1);
        // Kontrast anheben, damit die Dichte über den ganzen Druckbereich sichtbar variiert.
        let n = clamp((raw - 0.5) * 2.2 + 0.5, 0.0, 1.0);
        if (n > in.grain) {
            discard;
        }
    }
    return in.color;
}
