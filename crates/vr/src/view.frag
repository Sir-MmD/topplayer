// Picture coordinates run left to right and top to bottom, from 0 to 1.
in vec2 v_uv;
out vec4 color;

uniform sampler2D u_src;
uniform int u_projection, u_layout, u_output, u_lens;
uniform bool u_swap, u_mirror, u_wrap180;
uniform vec2 u_origin, u_size, u_shift;
uniform float u_fov, u_lens_angle;
uniform mat3 u_view, u_mix_left, u_mix_right;
// One eye of a headset: slopes of the view's edges (left, right, down, up), head turn, eye position in
// metres, and the cinema screen for flat films (width, height, distance).
uniform int u_eye;
uniform vec4 u_edges;
uniform mat3 u_head;
uniform vec3 u_from, u_screen;

const float PI = 3.14159265358979;
// How much smaller the picture is shown than stored, as a mipmap level.
float shrink = 0.0;

// Read one eye's picture. Clamping half a texel inside stops the eyes bleeding together.
vec3 read_eye(vec2 uv, int eye) {
    if (u_mirror) uv.x = 1.0 - uv.x;
    if (eye == 1) uv -= u_shift;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) return vec3(0.0);
    vec2 cells = u_layout == 1 ? vec2(2.0, 1.0) : u_layout == 2 ? vec2(1.0, 2.0) : vec2(1.0);
    vec2 half_texel = 0.5 * exp2(ceil(shrink)) * cells / vec2(textureSize(u_src, 0));
    uv = clamp(uv, half_texel, 1.0 - half_texel);
    int slot = u_swap ? 1 - eye : eye;
    if (u_layout == 1) uv.x = (uv.x + float(slot)) * 0.5;
    if (u_layout == 2) uv.y = (uv.y + float(slot)) * 0.5;
    return textureLod(u_src, uv, shrink).rgb;
}

// A 3x2 grid of faces. `p` is the position on the face, -1 to 1, y down.
vec2 face_uv(vec2 cell, vec2 p) {
    vec2 grid = vec2(3.0, 2.0);
    vec2 inside = 0.5 * exp2(ceil(shrink)) * vec2(grid) / vec2(textureSize(u_src, 0));
    return (cell + clamp(p * 0.5 + 0.5, inside, 1.0 - inside)) / grid;
}

vec2 cube_uv(vec3 d, bool eac) {
    vec3 a = abs(d);
    vec2 p;
    int face; // 0 right, 1 left, 2 up, 3 down, 4 front, 5 back
    if (a.x >= a.y && a.x >= a.z) {
        face = d.x > 0.0 ? 0 : 1;
        p = vec2(d.x > 0.0 ? d.z : -d.z, -d.y) / a.x;
    } else if (a.y >= a.z) {
        face = d.y > 0.0 ? 2 : 3;
        p = vec2(d.x, d.y > 0.0 ? -d.z : d.z) / a.y;
    } else {
        face = d.z < 0.0 ? 4 : 5;
        p = vec2(d.z < 0.0 ? d.x : -d.x, -d.y) / a.z;
    }
    if (!eac) {
        // Up and down faces meet the front face along their inner edge.
        return face_uv(vec2(float(face % 3), float(face / 3)), p);
    }
    p = atan(p) * 4.0 / PI;
    if (face == 1) return face_uv(vec2(0.0, 0.0), p);
    if (face == 4) return face_uv(vec2(1.0, 0.0), p);
    if (face == 0) return face_uv(vec2(2.0, 0.0), p);
    if (face == 3) return face_uv(vec2(0.0, 1.0), vec2(p.y, -p.x));
    if (face == 5) return face_uv(vec2(1.0, 1.0), vec2(-p.y, p.x));
    return face_uv(vec2(2.0, 1.0), vec2(p.y, -p.x));
}

vec3 look(vec3 d, int eye) {
    if (u_projection == 3) {
        float off_axis = acos(clamp(-d.z, -1.0, 1.0));
        float r = off_axis / u_lens_angle;
        if (r > 0.5) return vec3(0.0);
        vec2 dir = length(d.xy) > 1e-6 ? normalize(d.xy) : vec2(0.0);
        return read_eye(vec2(0.5) + r * vec2(dir.x, -dir.y), eye);
    }
    if (u_projection >= 4) return read_eye(cube_uv(d, u_projection == 5), eye);
    float lon = atan(d.x, -d.z);
    float v = acos(clamp(d.y, -1.0, 1.0)) / PI;
    if (u_projection == 1) return read_eye(vec2(lon / (2.0 * PI) + 0.5, v), eye);
    if (abs(lon) > PI * 0.5) {
        if (!u_wrap180) return vec3(0.0);
        lon = sign(lon) * PI - lon;
    }
    return read_eye(vec2(lon / PI + 0.5, v), eye);
}

vec3 view(vec2 uv, int eye, float aspect) {
    if (u_projection == 0) return read_eye(uv, eye);
    float fov = u_fov;
    float turn = 0.0;
    if (u_lens == 2) {
        vec2 cell = min(floor(uv * 2.0), 1.0);
        uv = uv * 2.0 - cell;
        // Top: front, left. Bottom: right, rear.
        turn = cell.y == 0.0 ? cell.x * -0.5 * PI : (cell.x == 0.0 ? 0.5 : 1.0) * PI;
        fov = 0.5 * PI;
    }
    vec2 p = (uv * 2.0 - 1.0) * vec2(1.0, -1.0 / aspect);
    vec3 d;
    if (u_lens == 1) {
        p *= 2.0 * tan(fov * 0.5);
        float r2 = dot(p, p);
        d = vec3(4.0 * p, r2 - 4.0) / (r2 + 4.0);
    } else {
        d = normalize(vec3(p * tan(fov * 0.5), -1.0));
    }
    if (turn != 0.0) d = vec3(cos(turn) * d.x - sin(turn) * d.z, d.y, sin(turn) * d.x + cos(turn) * d.z);
    return look(normalize(u_view * d), eye);
}

vec3 headset(vec2 uv, int eye) {
    // The angle that one eye's picture spans, straight ahead.
    float span = u_projection == 0 ? u_screen.x / u_screen.z : u_projection == 1 ? 2.0 * PI : u_projection == 2 ? PI : u_projection == 3 ? u_lens_angle : 1.5 * PI;
    float stored = float(textureSize(u_src, 0).x) / (u_layout == 1 ? 2.0 : 1.0) / span;
    shrink = max(0.0, log2(stored * (u_edges.y - u_edges.x) / u_size.x));
    vec3 d = u_head * vec3(mix(u_edges.x, u_edges.y, uv.x), mix(u_edges.w, u_edges.z, uv.y), -1.0);
    if (u_projection != 0) return look(normalize(u_view * d), eye);
    if (d.z > -1e-4) return vec3(0.0);
    vec2 hit = u_from.xy + d.xy * ((u_screen.z + u_from.z) / -d.z);
    return read_eye(vec2(0.5) + hit / u_screen.xy * vec2(1.0, -1.0), eye);
}

void main() {
    vec2 uv = vec2(v_uv.x, 1.0 - v_uv.y);
    vec2 px = gl_FragCoord.xy - u_origin;
    float row = floor(u_size.y - px.y);
    float aspect = u_size.x / u_size.y;
    vec3 c;
    if (u_output == 9) {
        c = headset(uv, u_eye);
    } else if (u_output == 2) {
        c = view(vec2(fract(uv.x * 2.0), uv.y), uv.x < 0.5 ? 0 : 1, aspect);
    } else if (u_output == 3) {
        c = view(vec2(uv.x, fract(uv.y * 2.0)), uv.y < 0.5 ? 0 : 1, aspect);
    } else if (u_output == 7) {
        c = u_mix_left * view(uv, 0, aspect) + u_mix_right * view(uv, 1, aspect);
    } else {
        int eye = 0;
        if (u_output == 1) eye = 1;
        if (u_output == 4) eye = int(mod(row, 2.0));
        if (u_output == 5) eye = int(mod(floor(px.x), 2.0));
        if (u_output == 6) eye = int(mod(floor(px.x) + row, 2.0));
        c = view(uv, eye, aspect);
    }
    color = vec4(clamp(c, 0.0, 1.0), 1.0);
}
