struct Uniforms {
    view_proj: mat4x4<f32>,
    /// x: sideways shear, y: forward shear, z: breath, w: squat
    body: vec4<f32>,
    /// x: head turn, y: head nod, z: head tilt, w: head drop (breath / sleep)
    head: vec4<f32>,
    /// head rotation pivot (world), w: body widen
    pivot: vec4<f32>,
    motion: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var coat_maps: texture_2d_array<f32>;
@group(0) @binding(2) var coat_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) group: u32,
    @location(3) coat_uv: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) coat_uv: vec2<f32>,
    @location(2) @interpolate(flat) layer: u32,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var p = in.position;
    let sx = u.body.x;
    let fwd = u.body.y;
    let breath = u.body.z;
    let squat = u.body.w;
    let widen = u.pivot.w;

    // The body shears — its base stays planted — and breathes about the desk.
    if (in.group == 3u) {
        p = vec3<f32>(
            p.x * (widen + 0.012 * (1.0 + u.motion.z) * breath - 0.03 * u.motion.x) + sx * p.y,
            p.y * squat * (1.0 - fwd * fwd * 0.35) * (1.0 + 0.012 * breath + 0.05 * u.motion.x),
            p.z * (u.motion.y + 0.02 * breath) + fwd * p.y,
        );
    }

    // The head rides the sheared body (so the neck stays attached) but is
    // rotated rigidly about its own centre: tilt, then turn, then nod — the
    // same composition as the reference's Euler XYZ.
    if (in.group == 4u) {
        // The skull geometry is baked at the rest pivot. Rotate it about that
        // rest centre, then move it to where the sheared body carries it — the
        // translation must come after the rotation, or the head stays put while
        // the body leans away and the neck tears open.
        let squash = 1.0 - fwd * fwd * 0.35;
        let center = vec3<f32>(
            u.pivot.x + sx * u.pivot.y,
            u.pivot.y * squash * squat + u.head.w,
            u.pivot.z + fwd * u.pivot.y,
        );
        var q = p - u.pivot.xyz;
        let cz = cos(u.head.z);
        let sz = sin(u.head.z);
        q = vec3<f32>(q.x * cz - q.y * sz, q.x * sz + q.y * cz, q.z);
        let cy = cos(u.head.x);
        let sy = sin(u.head.x);
        q = vec3<f32>(q.x * cy + q.z * sy, q.y, -q.x * sy + q.z * cy);
        let cx = cos(u.head.y);
        let sxr = sin(u.head.y);
        q = vec3<f32>(q.x, q.y * cx - q.z * sxr, q.y * sxr + q.z * cx);
        // Same vertical squash as the body, so the skull keeps the neck covered.
        q.y *= squash;
        p = q + center;
    }

    if (in.group == 5u) {
        let q = p - vec3<f32>(0.0, 0.0, 0.08);
        let c = cos(u.motion.w);
        let s = sin(u.motion.w);
        p = vec3<f32>(q.x * c - q.y * s, q.x * s + q.y * c, q.z) + vec3<f32>(0.0, 0.0, 0.08);
    }

    var out: VertexOut;
    out.clip = u.view_proj * vec4<f32>(p, 1.0);
    out.color = in.color;
    out.coat_uv = in.coat_uv;
    out.layer = select(select(select(select(0u, 1u, in.group == 4u || in.group == 7u), 2u, in.group == 8u), 3u, in.group == 9u), 4u, in.coat_uv.y < 0.0);
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let dx = dpdx(in.coat_uv);
    let dy = dpdy(in.coat_uv);
    if (in.layer < 4u) {
        let color = textureSampleGrad(coat_maps, coat_sampler, in.coat_uv, i32(in.layer), dx, dy);
        return vec4<f32>(color.rgb * color.a, color.a);
    }
    return vec4<f32>(in.color, 1.0);
}
