struct Options {
    size_offset: vec4<f32>,
    color_opacity: vec4<f32>,
    backdrop: vec4<f32>,
};
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> options: Options;

@vertex
fn vs_main(@builtin(vertex_index) id: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4<f32>(p * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}
fn transmittance(uv: vec2<f32>) -> f32 {
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) { return 1.0; }
    return 1.0 - textureSampleLevel(source, linear_sampler, uv, 0.0).a;
}
@fragment
fn fs_main(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = p.xy * options.size_offset.xy;
    let offset = options.size_offset.zw;
    let original = textureLoad(source, vec2<i32>(p.xy), 0);
    var alpha = original.a;
    if (offset.x > 0.0) {
        let center = 1.0 - original.a;
        let axes = transmittance(uv + vec2<f32>(offset.x, 0.0))
                 * transmittance(uv - vec2<f32>(offset.x, 0.0))
                 * transmittance(uv + vec2<f32>(0.0, offset.y))
                 * transmittance(uv - vec2<f32>(0.0, offset.y));
        let corners = transmittance(uv + offset) * transmittance(uv - offset)
                    * transmittance(uv + vec2<f32>(offset.x, -offset.y))
                    * transmittance(uv + vec2<f32>(-offset.x, offset.y));
        alpha = 1.0 - center * center * center * center * axes * axes * corners;
    }
    let rgb = original.rgb + options.color_opacity.rgb * max(alpha - original.a, 0.0);
    let group = vec4<f32>(rgb, alpha) * options.color_opacity.a;
    return group + options.backdrop * (1.0 - group.a);
}
