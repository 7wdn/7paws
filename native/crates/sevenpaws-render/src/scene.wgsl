struct Uniforms {
    view_proj: mat4x4<f32>,
    /// x: lean, y: head turn, z: head nod, w: breath
    pose: vec4<f32>,
    /// head rotation pivot (world)
    pivot: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) group: u32,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var p = in.position;
    // The cat leans toward the cursor around its base and breathes.
    if (in.group == 3u || in.group == 4u) {
        let c = cos(u.pose.x);
        let s = sin(u.pose.x);
        let d = p.xy - vec2<f32>(0.0, 0.1);
        p = vec3<f32>(d.x * c - d.y * s, 0.1 + d.x * s + d.y * c, p.z);
        p = vec3<f32>(p.x, p.y * (1.0 + 0.012 * u.pose.w), p.z * (1.0 + 0.02 * u.pose.w));
    }
    // The head turns toward the cursor and nods at the keys.
    if (in.group == 4u) {
        var q = p - u.pivot.xyz;
        let cy = cos(u.pose.y);
        let sy = sin(u.pose.y);
        q = vec3<f32>(q.x * cy + q.z * sy, q.y, -q.x * sy + q.z * cy);
        let cx = cos(u.pose.z);
        let sx = sin(u.pose.z);
        q = vec3<f32>(q.x, q.y * cx - q.z * sx, q.y * sx + q.z * cx);
        p = q + u.pivot.xyz;
    }
    var out: VertexOut;
    out.clip = u.view_proj * vec4<f32>(p, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
