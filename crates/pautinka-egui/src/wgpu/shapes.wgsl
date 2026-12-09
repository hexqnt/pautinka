struct Uniforms {
    scale: vec2<f32>,
    feather: f32,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

const ELLIPSE = 0u;
const RECT = 1u;
const TRIANGLE = 2u;
const LINE = 3u;
const POLYLINE = 4u;
const CURVE = 8u;

struct Shape {
    @location(0) ab: vec4<f32>,
    @location(1) cd: vec4<f32>,
    @location(2) width: f32,
    @location(3) kind: u32,
    @location(4) stroke: vec4<f32>,
    @location(5) fill: vec4<f32>,
}

struct Raster {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) style: vec4<f32>,
    @location(2) @interpolate(flat) stroke: vec4<f32>,
    @location(3) @interpolate(flat) fill: vec4<f32>,
    @location(4) @interpolate(flat) kind: u32,
    @location(5) @interpolate(flat) corner_radius: f32,
}

@vertex
fn vs_main(shape: Shape, @builtin(vertex_index) vertex: u32) -> Raster {
    let a = shape.ab.xy;
    let b = shape.ab.zw;
    let c = shape.cd.xy;
    let d = shape.cd.zw;
    let half_feather = uniforms.feather * 0.5;
    var point: vec2<f32>;
    var out: Raster;
    out.kind = shape.kind;
    out.stroke = shape.stroke;
    out.fill = shape.fill;
    out.corner_radius = 0.0;

    if shape.kind <= RECT {
        let corner = min(vertex, 3u);
        let x = select(-1.0, 1.0, (corner & 1u) != 0u);
        let y = select(-1.0, 1.0, corner >= 2u);
        out.local = vec2<f32>(x, y) * (b + c.x + half_feather);
        point = a + out.local;
        out.style = vec4<f32>(b, c.x, shape.width);
        out.corner_radius = c.y;
    } else if shape.kind == TRIANGLE {
        point = select(select(c, b, vertex == 1u), a, vertex == 0u);
        let coverage = select(select(d.y, d.x, vertex == 1u), shape.width, vertex == 0u);
        out.local = vec2<f32>(coverage, 0.0);
    } else {
        let segments = max(shape.kind, CURVE + 1u) - CURVE;
        let last = 2u * (segments + 3u) - 1u;
        // Короткие фигуры дополняются вырожденными треугольниками до размера пакета.
        let corner = min(vertex, last);
        let side = select(-1.0, 1.0, (corner & 1u) != 0u);
        let section = corner / 2u;
        let t = f32(clamp(section, 1u, segments + 1u) - 1u) / f32(segments);
        var tangent = b - a;
        if shape.kind >= CURVE {
            let ab = mix(a, b, t);
            let bc = mix(b, c, t);
            let cd = mix(c, d, t);
            let abc = mix(ab, bc, t);
            let bcd = mix(bc, cd, t);
            point = mix(abc, bcd, t);
            tangent = bcd - abc;
            if dot(tangent, tangent) == 0.0 {
                tangent = d - a;
            }
        } else {
            point = mix(a, b, t);
        }
        let tangent_length = length(tangent);
        tangent = tangent / max(tangent_length, 0.000001);
        let joined = shape.kind >= POLYLINE && shape.kind < CURVE;
        let start = section == 0u && (!joined || (shape.kind & 1u) != 0u);
        let end = section == segments + 2u && (!joined || (shape.kind & 2u) != 0u);
        let cap = select(0.0, half_feather, end) - select(0.0, half_feather, start);
        let normal = select(vec2<f32>(-tangent.y, tangent.x), mix(c, d, t), joined);
        let across = side * (shape.width * 0.5 + half_feather);
        point += tangent * cap + normal * across;
        out.local = vec2<f32>(across, select(1.0, 0.0, start || end));
        out.style = vec4<f32>(shape.width * 0.5, 0.0, 0.0, 0.0);
    }
    out.position = vec4<f32>(point * uniforms.scale + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    return out;
}

fn paint(in: Raster) -> vec4<f32> {
    let feather = max(uniforms.feather, 0.0001);
    if in.kind >= LINE {
        let opacity = clamp(0.5 + (in.style.x - abs(in.local.x)) / feather, 0.0, min(2.0 * in.style.x / feather, 1.0));
        return in.stroke * (opacity * in.local.y);
    }
    if in.kind == TRIANGLE {
        return in.stroke * in.local.x;
    }

    let radius = in.style.xy;
    var distance: f32;
    if in.kind == ELLIPSE {
        let k0 = length(in.local / radius);
        let k1 = length(in.local / (radius * radius));
        distance = select(-min(radius.x, radius.y), k0 * (k0 - 1.0) / max(k1, 0.000001), k1 > 0.0);
    } else {
        let q = abs(in.local) - radius + in.corner_radius;
        distance = min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - in.corner_radius;
    }
    let outer = clamp(0.5 + (in.style.z - distance) / feather, 0.0, 1.0);
    let inner = clamp(0.5 + (in.style.z - in.style.w - distance) / feather, 0.0, 1.0);
    return in.stroke * (outer - inner) + in.fill * inner;
}

@fragment
fn fs_main(in: Raster) -> @location(0) vec4<f32> {
    return paint(in);
}

@fragment
fn fs_srgb(in: Raster) -> @location(0) vec4<f32> {
    let c = paint(in);
    let linear = select(pow((c.rgb + 0.055) / 1.055, vec3<f32>(2.4)), c.rgb / 12.92, c.rgb <= vec3<f32>(0.04045));
    return vec4<f32>(linear, c.a);
}
