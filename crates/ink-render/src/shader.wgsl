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
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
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
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
