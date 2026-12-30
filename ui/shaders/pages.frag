#version 440
// Every other wallpaper, as the edge of a book: one page each in its own colour, thinner
// the further away. The inverse of Blades.qml's edge(), so both always line up.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float lean;
    vec2 screen;
    float leftEdge;
    float rightEdge;
    float spread;
    float position;
    float count;
};
layout(binding = 1) uniform sampler2D colours;

float straight(vec2 p) {
    float half_ = 0.5 * screen.x, shift = lean * p.y;
    float x = p.x - shift;
    return x > 0.0 ? x / (1.0 - shift / half_) : x / (1.0 + shift / half_);
}

// One page: its colour, dark where it tucks under the page nearer the front.
vec3 leaf(float page, float into, float way, float density) {
    vec2 at = vec2((clamp(page, 0.0, count - 1.0) + 0.5) / count, 0.5);
    float curl = 1.0 - 0.62 * exp(-(way > 0.0 ? into : 1.0 - into) / (0.22 + 7.0 * density));
    return textureLod(colours, at, max(0.0, log2(density))).rgb * 0.86 * mix(curl, 0.72, smoothstep(0.15, 0.5, density));
}

void main() {
    vec2 p = (qt_TexCoord0 - 0.5) * screen;
    float x = straight(p), way = x > rightEdge ? 1.0 : -1.0;
    float inner = way > 0.0 ? rightEdge : -leftEdge, room = 0.5 * screen.x - inner;
    float beyond = way > 0.0 ? count - 1.0 - position : position;
    float r = (way * x - inner) / max(room, 0.001);
    if (r <= 0.0 || r >= 1.0 || beyond <= 0.0) discard;
    r *= beyond / (beyond + spread);
    float away = spread * r / (1.0 - r) + 0.5;
    float at = count - 1.0 >= 0.0 ? position + way * away + 0.5 : 0.0; // floor() is the page
    float density = fwidth(away);                                      // pages per pixel
    // The pixel over a page's edge gets a share of both pages.
    float page = floor(at), into = at - page;
    float share = clamp((into - 1.0 + 0.5 * density) / max(density, 1e-5), 0.0, 0.5)
        - clamp((0.5 * density - into) / max(density, 1e-5), 0.0, 0.5);
    vec3 colour = mix(leaf(page, into, way, density), share > 0.0 ? leaf(page + 1.0, 0.0, way, density)
        : leaf(page - 1.0, 1.0, way, density), abs(share));
    fragColor = vec4(colour, 1.0) * qt_Opacity;
}
