#version 440
// One wallpaper seen through its slanted blade. Edges live in "straight" space, where a
// leaning edge has one x; the picture itself is never sheared.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float lean;       // sideways px per px of height, at the middle of the screen
    vec2 screen;      // logical px
    vec4 box;         // this item: x, y, width, height
    float from;       // straight x of both edges, 0 is the middle of the screen
    float to;
    float centre;     // where the picture's middle is
    float zoom;
    float front;      // 1 the blade in front, 0 a page beside it
    float side;       // -1 left of the front, 1 right of it
    float light;
    float sharp;
    float lowAspect;
    float highAspect;
    float ink;        // shade under the words, from the lower left
    float ear;        // px of the folded corner of a favourite
    vec2 reach;       // how far that shade goes: just past the words
    vec4 paper;       // the back of the folded corner
    vec4 rim;
};
layout(binding = 1) uniform sampler2D low;
layout(binding = 2) uniform sampler2D high;

float straight(vec2 p) {
    float half_ = 0.5 * screen.x, shift = lean * p.y;
    float x = p.x - shift;
    return x > 0.0 ? x / (1.0 - shift / half_) : x / (1.0 + shift / half_);
}

vec2 cover(vec2 uv, float source) {
    float aspect = screen.x / screen.y;
    vec2 part = source > aspect ? vec2(aspect / source, 1.0) : vec2(1.0, source / aspect);
    return uv * part + 0.5;
}

void main() {
    vec2 p = box.xy + qt_TexCoord0 * box.zw - 0.5 * screen;
    float x = straight(p), px = fwidth(x);
    float a = x - from, b = to - x;
    // Each blade reaches under the one nearer the front, so a seam has one soft edge, not two
    // half-transparent ones with whatever is behind showing through.
    float under = 1.5 * px;
    float inside = clamp((a + (side > 0.0 ? under : 0.0)) / px + 0.5, 0.0, 1.0)
        * clamp((b + (side < 0.0 ? under : 0.0)) / px + 0.5, 0.0, 1.0);
    if (inside <= 0.0) discard;

    vec2 uv = vec2(p.x - centre, p.y) / screen / zoom;
    vec3 colour = vec3(0.0);
    if (sharp < 1.0) {
        // A thumbnail at screen size: five taps turn its pixels into plain softness.
        vec2 at = cover(uv, lowAspect), o = 0.9 / vec2(textureSize(low, 0));
        colour = 0.36 * texture(low, at).rgb + 0.16 * (texture(low, at + o).rgb + texture(low, at - o).rgb
            + texture(low, at + vec2(o.x, -o.y)).rgb + texture(low, at + vec2(-o.x, o.y)).rgb);
    }
    if (sharp > 0.0) colour = mix(colour, texture(high, cover(uv, highAspect)).rgb, sharp);

    // Pages curl away from the one in front: dark where they tuck under it.
    float tucked = side > 0.0 ? a : b, wide = to - from;
    float shade = light * (1.0 - 0.62 * exp(-max(tucked, 0.0) / (0.22 * wide + 7.0)));
    colour *= mix(shade, 1.0, front);

    colour = mix(colour, rim.rgb, rim.a * front * clamp(1.6 - min(a, b), 0.0, 1.0));

    if (ink > 0.0) {
        vec2 corner = vec2(max(a, 0.0), 0.5 * screen.y - p.y) / reach;
        colour *= 1.0 - 0.88 * ink * front * smoothstep(0.0, 0.55, 1.0 - length(corner));
    }

    // A favourite is a page with its corner folded over: outside the fold is the shadow under
    // the page, its mirror image inside shows the back of the paper.
    if (ear > 0.5) {
        float top = p.y + 0.5 * screen.y, fold = (b + top - ear) * 0.7071;
        colour = mix(paper.rgb * 0.1, colour, clamp(fold + 0.5, 0.0, 1.0));
        float flap = clamp(ear - b + 0.5, 0.0, 1.0) * clamp(ear - top + 0.5, 0.0, 1.0) * clamp(fold + 0.5, 0.0, 1.0);
        float shadow = exp(-max(max(b, top) - ear, 0.0) / 9.0) * step(b, 1.6 * ear) * step(top, 1.6 * ear);
        colour *= 1.0 - 0.45 * shadow * (1.0 - flap);
        colour = mix(colour, paper.rgb * mix(0.72, 1.0, clamp(fold / (0.7071 * ear), 0.0, 1.0)), flap);
    }
    fragColor = vec4(colour, 1.0) * inside * qt_Opacity;
}
