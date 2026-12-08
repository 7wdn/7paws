@group(0) @binding(0) var mask: texture_2d<f32>;
@group(0) @binding(1) var glyph_sampler: sampler;
struct Vertex {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) local: vec2<f32>,
    @location(3) width_alpha: vec2<f32>,
    @location(4) glyph_bounds: vec4<f32>,
};
struct Pixel {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) @interpolate(flat) width_alpha: vec2<f32>,
    @location(3) @interpolate(flat) glyph_bounds: vec4<f32>,
};
@vertex fn vs_main(v: Vertex) -> Pixel {
    return Pixel(vec4<f32>(v.position,0.0,1.0),v.uv,v.local,v.width_alpha,v.glyph_bounds);
}
fn sleep_mask(uv: vec2<f32>, bounds: vec4<f32>) -> f32 {
    if (any(uv < bounds.xy) || any(uv > bounds.xy+bounds.zw)) { return 0.0; }
    return textureSampleLevel(mask,glyph_sampler,uv,0.0).r;
}
fn rounded_distance(p: vec2<f32>, half_size: vec2<f32>) -> f32 {
    let q=abs(p)-half_size+7.0;
    return length(max(q,vec2<f32>(0.0)))+min(max(q.x,q.y),0.0)-7.0;
}
@fragment fn fs_main(p: Pixel) -> @location(0) vec4<f32> {
    // Derivatives must be evaluated before the varying sleep/key branch.
    let half_size=vec2<f32>(p.width_alpha.x,11.0);
    let d=rounded_distance(p.local,half_size);
    let aa=max(0.001,fwidth(d));
    if (p.width_alpha.x < 0.0) {
        let glyph=sleep_mask(p.uv,p.glyph_bounds);
        var a=glyph*p.width_alpha.y;
        if (p.width_alpha.x < -1.0) {
            let offset=select(vec2<f32>(1.0,0.0),vec2<f32>(0.0,2.0),p.width_alpha.x == -2.0);
            let text=sleep_mask(p.uv+offset*p.local,p.glyph_bounds);
            let top_shadow=select(sleep_mask(p.uv+vec2<f32>(1.0,-2.0)*p.local,p.glyph_bounds)*0.22,glyph*0.22,p.width_alpha.x == -2.0);
            var later=text;
            var coverage=top_shadow*(1.0-text);
            if (p.width_alpha.x == -3.0) {
                coverage=glyph*0.12*(1.0-top_shadow)*(1.0-text);
                later+=top_shadow*(1.0-text);
            }
            a=coverage*p.width_alpha.y/max(0.00001,1.0-later*p.width_alpha.y);
        }
        let ink=select(vec3<f32>(30.0,24.0,10.0),vec3<f32>(247.0,230.0,168.0),p.width_alpha.x == -1.0)/255.0;
        return vec4<f32>(ink*a,a);
    }
    let cover=clamp(0.5-d/aa,0.0,1.0);
    let inside=clamp(0.5-(d+1.0)/aa,0.0,1.0);
    let shadow=0.14*(1.0-smoothstep(-8.0,8.0,rounded_distance(p.local-vec2<f32>(0.0,3.0),half_size)));
    let a=cover+shadow*(1.0-cover);
    let paper=vec3<f32>(255.0,253.0,246.0)/255.0;
    let edge=mix(paper,vec3<f32>(20.0,20.0,18.0)/255.0,0.12);
    let glyph_extent=vec2<f32>(half_size.x-7.0,10.0);
    var glyph=0.0;
    if (all(abs(p.local)<glyph_extent)) { glyph=textureSampleLevel(mask,glyph_sampler,p.uv,0.0).r; }
    let ink=vec3<f32>(34.0,33.0,29.0)/255.0;
    return vec4<f32>(mix(edge*(cover-inside)+paper*inside,ink,glyph),mix(a,1.0,glyph))*p.width_alpha.y;
}
