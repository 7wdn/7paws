struct Uniforms {
    view_proj: mat4x4<f32>,
    /// lean angle (radians) around the cat's base
    lean: vec4<f32>,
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
    // The cat leans toward the cursor around its base.
    if (in.group == 3u) {
        let c = cos(u.lean.x);
        let s = sin(u.lean.x);
        let d = p.xy - vec2<f32>(0.0, 0.1);
        p = vec3<f32>(d.x * c - d.y * s, 0.1 + d.x * s + d.y * c, p.z);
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
