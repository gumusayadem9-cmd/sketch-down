//! Drawing with OpenGL 3.3 core or OpenGL ES 3. Buffers are uploaded only when a scene
//! changes, and whatever is switched off (shadows, X-ray) has no programs, textures or passes.

mod shot;

use crate::camera::corners;
use crate::look::{FaceStyle, Rgb, STRAY, STROKES, Style};
use crate::material::{Id, Materials, Picture, Texture};
use crate::render::{LINE_WORDS, LineLook, Scene, TRI_WORDS, line};
use eframe::glow::{self, HasContext};
use glam::{DMat4, DVec3, Mat4, Vec3, Vec4};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// Per-frame parameters, detached from the app so the paint callback can own them.
pub struct View {
    pub mvp: Mat4,
    /// The same for the grid and axes, which belong to the group being edited.
    pub guides: Mat4,
    /// The eye with w = 1, or in parallel projection the direction toward the viewer with w = 0.
    pub eye: Vec4,
    /// Dot product with a world point gives its depth in front of the eye.
    pub depth: Vec4,
    /// Direction seen at the middle of the picture, and how it changes toward the right and upper border.
    pub rays: [Vec3; 3],
    /// Direction toward a lamp carried by the viewer.
    pub light: Vec3,
    pub size: [f32; 2],
    /// Clip-space depth of two pixels: lines are drawn that much in front of faces.
    pub pull: f32,
    /// Depth of the model's near and far side.
    pub extent: [f32; 2],
    /// Directions of the drawing axes, as columns.
    pub axes_along: Mat4,
    pub grid: bool,
    pub axes: bool,
    /// Edges, and everything else made of lines.
    pub lines: bool,
    /// Sky, ground and background; without them the picture is transparent there.
    pub backdrop: bool,
    pub style: Style,
    /// Depths where fog begins and is complete, and its colour.
    pub fog: Option<([f32; 2], Rgb)>,
    pub sun: Option<Sunlight>,
}

pub struct Sunlight {
    /// Toward the sun.
    pub dir: Vec3,
    pub light: f32,
    pub dark: f32,
    pub shadows: Option<Casting>,
}

/// How the shadow map is laid out in the world.
#[derive(Clone, Copy, PartialEq)]
pub struct Casting {
    matrix: Mat4,
    /// Size of a map pixel in the world.
    texel: f32,
    pub on_faces: bool,
    /// Rectangle on the ground (z = 0) that shadows may reach.
    pub ground: Option<Vec4>,
}

const MAP: i32 = 4096;

impl Casting {
    /// Fits the map to the model. `None` when the sun is too low to cast anything sensible.
    pub fn new(bounds: (DVec3, DVec3), sun: DVec3, on_faces: bool, on_ground: bool) -> Option<Self> {
        if sun.z < 0.02 {
            return None;
        }
        let up = if sun.z > 0.99 { DVec3::Y } else { DVec3::Z };
        let mid = (bounds.0 + bounds.1) * 0.5;
        let view = DMat4::look_to_rh(mid, -sun, up);
        let all = corners(bounds);
        let on_map = all.map(|p| view.transform_point3(p));
        let (lo, hi) = on_map.iter().fold((on_map[0], on_map[0]), |(l, h), p| (l.min(*p), h.max(*p)));
        let size = (hi - lo).max_element().max(1e-3);
        // A few spare pixels, and spare depth for the bias.
        let pad = size * 0.002;
        let clip = DMat4::orthographic_rh_gl(
            lo.x - pad, hi.x + pad, lo.y - pad, hi.y + pad, -hi.z - pad, -lo.z + pad,
        );
        let ground = (on_ground && bounds.1.z > 0.0).then(|| {
            // Where the sun's rays through the box above the ground meet it.
            let feet = all.map(|p| p - sun * (p.z.max(0.0) / sun.z));
            let (l, h) = feet.iter().fold((feet[0], feet[0]), |(l, h), p| (l.min(*p), h.max(*p)));
            glam::dvec4(l.x - pad, l.y - pad, h.x + pad, h.y + pad).as_vec4()
        });
        let texel = (hi - lo).truncate().max_element().max(1e-3) / MAP as f64;
        Some(Self { matrix: (clip * view).as_mat4(), texel: texel as f32, on_faces, ground })
    }
}

struct Program {
    id: glow::Program,
    at: HashMap<&'static str, glow::UniformLocation>,
}

struct Stream {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    count: i32,
    /// How many words there is room for.
    room: usize,
}

struct Layer {
    tris: Stream,
    lines: Stream,
    /// Something in it is clear by itself.
    clear: bool,
    rev: u64,
}

/// Both layers' faces in one buffer, drawn far to near: all of them, or those that are clear by themselves.
struct Sorted {
    stream: Stream,
    order: glow::Buffer,
    data: Vec<u32>,
    revs: [u64; 2],
    all: bool,
    /// Where the current order was computed from.
    from: Vec4,
}

/// The materials' pictures, all stretched to one size: layers of a single texture.
struct Skins {
    of: Arc<Materials>,
    /// Absent while no material has a picture.
    map: Option<glow::Texture>,
}

struct Shadow {
    fbo: glow::Framebuffer,
    map: glow::Texture,
    drawn: Option<([u64; 2], Casting)>,
}

/// Programs needed only while shadows are on.
struct Lit {
    mesh: Program,
    ground: Program,
    cast: Program,
}

pub struct Renderer {
    mesh: Program,
    wire: Program,
    sky: Program,
    /// Active model, then everything else.
    layers: [Layer; 2],
    axes: Stream,
    grid: Stream,
    /// For draws that need no attributes.
    empty: glow::VertexArray,
    sorted: Option<Sorted>,
    skins: Option<Skins>,
    lit: Option<Lit>,
    shadow: Option<Shadow>,
    /// The driver refused the shadow map; do not ask again every frame.
    no_shadows: bool,
}

const SKY_VS: &str = "
uniform vec3 mid; uniform vec3 right; uniform vec3 up; out vec3 ray;
void main(){
  vec2 q = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
  ray = mid + right*q.x + up*q.y;
  gl_Position = vec4(q, 0.0, 1.0);
}";
const SKY_FS: &str = "
in vec3 ray; uniform vec3 low; uniform vec3 horizon; uniform vec3 high; out vec4 o;
void main(){
  float e = normalize(ray).z;
  vec3 sky = mix(horizon, high, smoothstep(0.0, 0.5, e));
  o = vec4(mix(low, sky, clamp(e/max(fwidth(e), 1e-6), 0.0, 1.0)), 1.0);
}";

const MESH_VS: &str = "
layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec4 c; layout(location=3) in float f;
layout(location=4) in vec2 t; uniform mat4 mvp; uniform float pull; out vec3 vp; out vec3 vn; out vec4 vc; out vec2 vt; flat out float vf;
void main(){
  gl_Position = mvp*vec4(p,1.0);
  // Before other faces in the same place, but still behind lines.
  if (fract(f) > 0.2) gl_Position.z -= 0.5*(pull + 5e-7*gl_Position.w);
  vp=p; vn=n; vc=c; vt=t; vf=f;
}";

/// Share of sunlight reaching a point: 3 × 3 samples, each filtered by the hardware.
const SHADOW_GLSL: &str = "
uniform highp sampler2DShadow map; uniform mat4 to_map; uniform float texel;
float lit(vec3 p, vec3 n){
  vec3 q = (to_map*vec4(p + n*texel*2.0, 1.0)).xyz*0.5 + 0.5;
  if (any(lessThan(q.xy, vec2(0.0))) || any(greaterThan(q.xy, vec2(1.0)))) return 1.0;
  q.z = clamp(q.z, 0.0, 1.0);
  vec2 s = 1.0/vec2(textureSize(map, 0));
  float sum = 0.0;
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++)
    sum += texture(map, vec3(q.xy + vec2(float(x), float(y))*s, q.z));
  return sum/9.0;
}";
const MESH_FS: &str = "
in vec3 vp; in vec3 vn; in vec4 vc; in vec2 vt; flat in float vf; out vec4 o;
uniform mediump sampler2DArray skin; uniform float skins;
uniform vec3 front; uniform vec3 back; uniform vec3 paper; uniform vec3 select;
uniform int mode; uniform float alpha; uniform float dots; uniform vec3 light;
uniform vec3 sun; uniform vec3 sunk;
uniform vec4 depth; uniform vec2 fog; uniform vec3 haze;
void main(){
  int f = int(vf + 0.5);
  bool coated = (f & (gl_FrontFacing ? 1 : 32)) != 0;
  vec3 n = normalize(gl_FrontFacing ? vn : -vn);
  vec3 base = gl_FrontFacing ? front : back;
  if ((f & 16) != 0) base = vc.rgb;
  else if (mode == 1) base = paper;
  else if (mode == 0 && coated) base = vc.rgb;
  float a = mode == 0 && coated ? alpha*vc.a : alpha;
  float layer = floor(vf/128.0 + 0.004);
  // Asked for everywhere, since the size of a pixel on the picture is only known where all neighbours ask.
  vec4 seen = texture(skin, vec3(vt, layer - 1.0));
  if ((f & 64) != 0 && !coated) discard;
  if (mode == 0 && coated && layer > 0.5 && layer < skins + 0.5) { base = seen.rgb; a *= seen.a; }
  if ((f & 4) != 0) base = mix(base, paper, 0.6);
  float lamp = max(dot(n, light), 0.0);
  float k = 0.75 + 0.27*lamp;
  if (sunk.z > 0.5) {
    float s = max(dot(n, sun), 0.0);
#ifdef SHADOWS
    // Clear faces receive none, as in SketchUp.
    if (s > 0.0 && a > 0.996) s *= lit(vp, n);
#endif
    k = sunk.y*(0.80 + 0.25*lamp) + sunk.x*s;
    if (mode == 1) k = mix(sunk.y, 1.0, min(s*20.0, 1.0));
  } else if (mode == 1) k = 1.0;
  vec3 col = base*min(k, 1.0);
  if ((f & 2) != 0) {
    // A screen of dots keeps the face's own colour readable.
    ivec2 q = ivec2(gl_FragCoord.xy/dots);
    bool dot_here = (q.y & 1) == 0 && ((q.x + (q.y & 2)) & 3) == 0;
    col = mix(col, select, dot_here ? 1.0 : 0.16);
    a = max(a, dot_here ? 1.0 : a);
  }
  col = mix(col, haze, clamp((dot(depth, vec4(vp, 1.0)) - fog.x)/(fog.y - fog.x), 0.0, 1.0));
  o = vec4(col*a, a);
}";

const GROUND_VS: &str = "
uniform vec4 area; uniform mat4 mvp; uniform float pull; out vec3 vp;
void main(){
  vp = vec3((gl_VertexID & 1) == 0 ? area.x : area.z, gl_VertexID < 2 ? area.y : area.w, 0.0);
  gl_Position = mvp*vec4(vp, 1.0);
  // Behind faces lying on the ground, which are shaded themselves.
  gl_Position.z = min(gl_Position.z + 2.0*(pull + 5e-7*gl_Position.w), gl_Position.w*0.99999);
}";
const GROUND_FS: &str = "
in vec3 vp; uniform float strength; uniform vec4 depth; uniform vec2 fog; out vec4 o;
void main(){
  float a = strength*(1.0 - lit(vp, vec3(0.0)));
  a *= 1.0 - clamp((dot(depth, vec4(vp, 1.0)) - fog.x)/(fog.y - fog.x), 0.0, 1.0);
  if (a < 0.004) discard;
  o = vec4(0.0, 0.0, 0.0, a);
}";
const CAST_VS: &str = "
layout(location=0) in vec3 p; layout(location=2) in vec4 c; layout(location=3) in float f; uniform mat4 to_map;
// Hidden faces, drawn only while selected, cast nothing. Clear ones cast a whole shadow or,
// where less than 70 % is stopped, none.
void main(){ gl_Position = mod(f, 16.0) > 7.5 || c.a < 0.699 ? vec4(2.0,2.0,2.0,1.0) : to_map*vec4(p,1.0); }";
const CAST_FS: &str = "void main(){}";

const WIRE_VS: &str = "
layout(location=0) in vec3 a; layout(location=1) in vec3 b; layout(location=2) in vec4 c; layout(location=3) in float w;
layout(location=4) in vec4 m; layout(location=5) in vec4 n;
uniform mat4 mvp; uniform vec2 size; uniform float scale; uniform float bias; uniform float pull;
uniform vec4 eye; uniform vec4 depth; uniform vec3 ink; uniform vec3 paper;
uniform float stray; uniform float stroke; uniform mat4 axis; uniform float by_axis;
uniform float thin; uniform float outline; uniform float run_on; uniform float tips; uniform vec2 cue;
out vec4 vc; out float off; out float along; out float far; flat out float half_w; flat out float len; flat out int vf;
// Where a stroke misses a point, from -1 to 1. It hangs on the point alone, so that curves stay whole.
vec2 miss(vec3 p){
  float h = mod(dot(p, vec3(12.9898, 78.233, 37.719)) + stroke*5.31, 6.2831853);
  return fract(sin(vec2(h, h + 2.1))*437.585)*2.0 - 1.0;
}
void main(){
  vf = int(n.w + 0.5);
  bool styled = w == 0.0;
  float width = w;
  if (styled) {
    // Both normals are turned as if the faces ran the same way round the edge, so equal
    // signs mean that both faces lie on the same side of it on the screen.
    // A face seen exactly from its side counts as turned away.
    vec3 v = normalize(eye.xyz - a*eye.w)/32767.0;
    bool contour = m.w < 1.5 || (m.w < 2.5 && dot(m.xyz, v)*dot(n.xyz, v) > -2e-4);
    if (contour && outline > 0.0) width = outline;
    else if ((vf & 1) == 0) width = thin;
    float d = dot(depth, vec4((a + b)*0.5, 1.0));
    if (cue.y > cue.x) width *= mix(2.2, 0.75, clamp((d - cue.x)/(cue.y - cue.x), 0.0, 1.0));
  }
  vec4 p = mvp*vec4(a,1.0), q = mvp*vec4(b,1.0);
  float dp = p.z+p.w, dq = q.z+q.w;
  if (width <= 0.0 || (dp < 0.0 && dq < 0.0)) {
    gl_Position = vec4(2.0,2.0,2.0,1.0);
    vc = vec4(0.0); off = 0.0; along = 0.0; far = 0.0; half_w = 0.0; len = 0.0;
    return;
  }
  if (dp < 0.0 && dq > 0.0) p = mix(p, q, dp/(dp-dq)+1e-5);
  else if (dq < 0.0 && dp > 0.0) q = mix(q, p, dq/(dq-dp)+1e-5);
  if (eye.w < 0.5) {
    // Depth is linear here, so an end moved to the far plane must move along the line as well.
    float fp = p.w*0.9999-p.z, fq = q.w*0.9999-q.z;
    if (fp < 0.0 && fq > 0.0) p = mix(p, q, fp/(fp-fq));
    else if (fq < 0.0 && fp > 0.0) q = mix(q, p, fq/(fq-fp));
  }
  float off_by = styled ? stray : 0.0;
  p.xy += miss(a)*off_by*scale*2.0/size*p.w;
  q.xy += miss(b)*off_by*scale*2.0/size*q.w;
  vec2 d = (q.xy/q.w - p.xy/p.w)*size*0.5;
  len = length(d);
  d = len > 1e-6 ? d/len : vec2(1.0,0.0);
  float s = (gl_VertexID & 1) == 0 ? -1.0 : 1.0;
  bool end = gl_VertexID >= 2;
  vec4 r = end ? q : p;
  half_w = 0.5*width*scale;
  bool plain = styled && (vf & 3) == 0;
  float cap = half_w*0.5 + (plain ? run_on*scale : 0.0);
  // One extra pixel on each side leaves room for the antialiased falloff.
  float reach = half_w + 1.0 + (plain ? tips*scale : 0.0);
  off = reach*s;
  along = end ? len + cap : -cap;
  // Across the screen the inverse of the depth changes evenly in perspective.
  far = eye.w > 0.5 ? 1.0/r.w : dot(depth, vec4(end ? b : a, 1.0));
  r.xy += (vec2(-d.y,d.x)*reach*s + (end ? d : -d)*cap) * 2.0/size * r.w;
  // A face falling away steeply from its far edge rises above the inner half of the line,
  // which has to be pulled in front of it by as much.
  // Marks of the selection come in front of any outline they coincide with.
  float steep = bias > 0.0 && w > 2.0 ? 2.6 : 1.0;
  if (bias > 0.0) {
    vec3 v = normalize(eye.xyz - a*eye.w);
    for (int i = 0; i < 2; i++) {
      vec3 side = i == 0 ? m.xyz : n.xyz;
      if (dot(side, side) > 0.0) {
        float k = abs(dot(normalize(side), v));
        steep = max(steep, min((half_w + off_by*scale + 0.7)*sqrt(1.0 - min(k*k, 1.0))/max(k, 0.05)*0.5, 2.5*max(half_w/scale, 1.0) + off_by));
      }
    }
  }
  r.z -= bias*(pull*steep + 5e-7*r.w);
  // Pushed back, the far end of an axis must not drop behind the far plane.
  if (bias < 0.0) r.z = min(r.z, r.w*0.99999);
  // Dividing here makes everything interpolate evenly across the screen, and precisely on long thin lines.
  r = vec4(r.xyz/r.w, 1.0);
  // What sticks out beyond the end keeps to the line's own slope.
  if (len > 1.0) r.z += (end ? cap : -cap)*(q.z/q.w - p.z/p.w)/len;
  gl_Position = r;
  vec3 own = ink;
  if (by_axis > 0.5) {
    vec3 along_axis = abs(normalize(b - a)*mat3(axis));
    if (along_axis.x > 0.99999) own = AXIS_X;
    else if (along_axis.y > 0.99999) own = AXIS_Y;
    else if (along_axis.z > 0.99999) own = AXIS_Z;
  }
  vc = c.a > 0.0 ? c : vec4((vf & 4) != 0 ? mix(own, paper, 0.6) : own, 1.0);
  if (!plain) vf |= 16;
}";
const WIRE_FS: &str = "
in vec4 vc; in float off; in float along; in float far; flat in float half_w; flat in float len; flat in int vf; out vec4 o;
uniform float scale; uniform vec4 eye; uniform float tips; uniform vec2 fog; uniform vec3 haze; uniform vec2 dash; uniform float fade;
void main(){
  float h = half_w;
  float inside = min(along, len - along);
  if ((vf & 16) == 0 && inside >= 0.0 && inside < 7.0*scale) h += tips*scale;
  if ((vf & 8) != 0 && mod(along, 6.0*scale) > 2.0*scale) discard;
  if (dash.x > 0.0 && mod(along, dash.x*scale) > dash.y*scale) discard;
  // Thinner than a pixel is drawn as a paler pixel, which keeps thin lines even.
  float a = vc.a * fade * clamp(h + 0.5 - abs(off), 0.0, min(2.0*h, 1.0));
  if (a < 0.004) discard;
  vec3 col = mix(vc.rgb, haze, clamp(((eye.w > 0.5 ? 1.0/far : far) - fog.x)/(fog.y - fog.x), 0.0, 1.0));
  o = vec4(col*a, a);
}";

fn rgb(c: Rgb) -> Vec3 {
    Vec3::from(c.map(|x| x as f32 / 255.0))
}
pub const SELECT: Rgb = [25, 90, 255];
pub const AXIS_COLORS: [Rgb; 3] = [[214, 48, 49], [30, 150, 70], [40, 90, 220]];
/// The same for the shaders.
fn axis_colors() -> String {
    let one = |(name, c): (char, Rgb)| format!("#define AXIS_{name} vec3({:?}, {:?}, {:?})\n", rgb(c).x, rgb(c).y, rgb(c).z);
    "XYZ".chars().zip(AXIS_COLORS).map(one).collect()
}

impl Program {
    /// # Safety
    /// This and every other `unsafe fn` here needs the GL context to be current.
    unsafe fn new(gl: &glow::Context, vs: &[&str], fs: &[&str]) -> Result<Self, String> {
        unsafe {
            let head = if gl.version().is_embedded {
                "#version 300 es\nprecision highp float; precision highp int;\n"
            } else {
                "#version 330 core\n"
            };
            let id = gl.create_program()?;
            for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
                let s = gl.create_shader(kind)?;
                gl.shader_source(s, &format!("{head}{}", src.concat()));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    return Err(gl.get_shader_info_log(s));
                }
                gl.attach_shader(id, s);
                gl.delete_shader(s);
            }
            gl.link_program(id);
            if gl.get_program_link_status(id) {
                Ok(Self { id, at: HashMap::new() })
            } else {
                Err(gl.get_program_info_log(id))
            }
        }
    }
    unsafe fn at(&mut self, gl: &glow::Context, name: &'static str) -> Option<&glow::UniformLocation> {
        if !self.at.contains_key(name)
            && let Some(l) = unsafe { gl.get_uniform_location(self.id, name) }
        {
            self.at.insert(name, l);
        }
        self.at.get(name)
    }
    /// Sets one to four floats, or a matrix. The program must be in use.
    unsafe fn set(&mut self, gl: &glow::Context, name: &'static str, v: &[f32]) {
        unsafe {
            let at = self.at(gl, name);
            match *v {
                [x] => gl.uniform_1_f32(at, x),
                [x, y] => gl.uniform_2_f32(at, x, y),
                [x, y, z] => gl.uniform_3_f32(at, x, y, z),
                [x, y, z, w] => gl.uniform_4_f32(at, x, y, z, w),
                _ => gl.uniform_matrix_4_f32_slice(at, false, v),
            }
        }
    }
    unsafe fn set_int(&mut self, gl: &glow::Context, name: &'static str, v: i32) {
        unsafe { gl.uniform_1_i32(self.at(gl, name), v) }
    }
    unsafe fn fog(&mut self, gl: &glow::Context, fog: Option<([f32; 2], Rgb)>, depth: Vec4) {
        // Without fog it begins out of sight.
        let (range, color) = fog.unwrap_or(([1e30, 2e30], [0; 3]));
        unsafe {
            self.set(gl, "fog", &range);
            self.set(gl, "haze", &rgb(color).to_array());
            self.set(gl, "depth", &depth.to_array());
        }
    }
}

enum Attr {
    Float(i32),
    Color,
    Short4,
}

const TRI_LAYOUT: &[Attr] = &[Attr::Float(3), Attr::Float(3), Attr::Color, Attr::Float(1), Attr::Float(2)];
const LINE_LAYOUT: &[Attr] =
    &[Attr::Float(3), Attr::Float(3), Attr::Color, Attr::Float(1), Attr::Short4, Attr::Short4];

unsafe fn stream(gl: &glow::Context, lines: bool) -> Result<Stream, String> {
    unsafe {
        let (vao, vbo) = (gl.create_vertex_array()?, gl.create_buffer()?);
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        let (layout, words) = if lines { (LINE_LAYOUT, LINE_WORDS) } else { (TRI_LAYOUT, TRI_WORDS) };
        let (stride, mut at) = (words as i32 * 4, 0);
        for (i, a) in layout.iter().enumerate() {
            let (n, kind, norm, bytes) = match a {
                Attr::Float(n) => (*n, glow::FLOAT, false, n * 4),
                Attr::Color => (4, glow::UNSIGNED_BYTE, true, 4),
                Attr::Short4 => (4, glow::SHORT, false, 8),
            };
            let i = i as u32;
            gl.vertex_attrib_pointer_f32(i, n, kind, norm, stride, at);
            gl.enable_vertex_attrib_array(i);
            gl.vertex_attrib_divisor(i, lines as u32);
            at += bytes;
        }
        debug_assert_eq!(at, stride);
        gl.bind_vertex_array(None);
        Ok(Stream { vao, vbo, count: 0, room: 0 })
    }
}

fn bytes(data: &[u32]) -> &[u8] {
    // SAFETY: any bit pattern is a valid byte, and the length is that of the same allocation.
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), std::mem::size_of_val(data)) }
}

unsafe fn upload(gl: &glow::Context, s: &mut Stream, data: &[u32], words: usize) {
    unsafe {
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(s.vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(data), glow::DYNAMIC_DRAW);
        (s.count, s.room) = ((data.len() / words) as i32, data.len());
    }
}
/// The same when only what lies in `changed` is not there yet.
unsafe fn refresh(gl: &glow::Context, s: &mut Stream, data: &[u32], words: usize, changed: Option<Range<usize>>) {
    unsafe {
        let Some(r) = changed.filter(|_| data.len() <= s.room) else { return upload(gl, s, data, words) };
        if !r.is_empty() {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(s.vbo));
            gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, r.start as i32 * 4, bytes(&data[r]));
        }
        s.count = (data.len() / words) as i32;
    }
}

/// As many layers as every driver offers.
const LAYERS: usize = 256;

fn picture((_, t): (Id, &Texture)) -> *const Picture {
    Arc::as_ptr(&t.image)
}

unsafe fn skins(gl: &glow::Context, all: &Materials) -> Option<glow::Texture> {
    let sizes = all.textured().map(|(_, t)| t.image.size[0].max(t.image.size[1]));
    let largest = sizes.max()?;
    let layers = all.textured().count().min(LAYERS);
    // Together at most some 350 MB with their reductions.
    let most = match layers {
        0..=4 => 2048,
        5..=64 => 1024,
        _ => 512,
    };
    let side = largest.next_power_of_two().clamp(64, most) as i32;
    unsafe {
        let map = gl.create_texture().ok()?;
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(map));
        let (format, kind) = (glow::RGBA, glow::UNSIGNED_BYTE);
        let empty = glow::PixelUnpackData::Slice(None);
        gl.tex_image_3d(glow::TEXTURE_2D_ARRAY, 0, glow::RGBA8 as i32, side, side, layers as i32, 0, format, kind, empty);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        for (i, m) in all.textured().take(layers).enumerate() {
            let Some(mut px) = m.1.image.pixels(side as u32, side as u32) else { continue };
            // Pictures begin at the top, textures at the bottom.
            let row = side as usize * 4;
            for y in 0..side as usize / 2 {
                let (a, b) = px.split_at_mut((side as usize - 1 - y) * row);
                a[y * row..][..row].swap_with_slice(&mut b[..row]);
            }
            let data = glow::PixelUnpackData::Slice(Some(&px));
            gl.tex_sub_image_3d(glow::TEXTURE_2D_ARRAY, 0, 0, 0, i as i32, side, side, 1, format, kind, data);
        }
        gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
        for (k, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::REPEAT),
            (glow::TEXTURE_WRAP_T, glow::REPEAT),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, k, v as i32);
        }
        if gl.supported_extensions().contains("GL_EXT_texture_filter_anisotropic") {
            gl.tex_parameter_f32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_MAX_ANISOTROPY_EXT, 8.0);
        }
        gl.active_texture(glow::TEXTURE0);
        Some(map)
    }
}

unsafe fn layer(gl: &glow::Context) -> Result<Layer, String> {
    unsafe { Ok(Layer { tris: stream(gl, false)?, lines: stream(gl, true)?, clear: false, rev: u64::MAX }) }
}

impl Renderer {
    pub fn new(gl: &Arc<glow::Context>) -> Result<Self, String> {
        let (mut grid, mut axes) = (vec![], vec![]);
        const R: i32 = 25;
        for i in -R..=R {
            let c = if i % 5 == 0 { [120, 130, 145, 90] } else { [130, 140, 155, 45] };
            let (t, r) = (i as f64, R as f64);
            line(&mut grid, DVec3::new(t, -r, 0.), DVec3::new(t, r, 0.), LineLook::fixed(c, 1.0));
            line(&mut grid, DVec3::new(-r, t, 0.), DVec3::new(r, t, 0.), LineLook::fixed(c, 1.0));
        }
        for (d, [r, g, b]) in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().zip(AXIS_COLORS) {
            line(&mut axes, DVec3::ZERO, d * 1000.0, LineLook::fixed([r, g, b, 255], 1.5));
            line(&mut axes, DVec3::ZERO, d * -1000.0, LineLook { dotted: true, ..LineLook::fixed([r, g, b, 255], 1.5) });
        }
        // SAFETY: called from eframe's creation hook, with the context current.
        unsafe {
            let mut r = Self {
                mesh: Program::new(gl, &[MESH_VS], &[MESH_FS])?,
                wire: Program::new(gl, &[&axis_colors(), WIRE_VS], &[WIRE_FS])?,
                sky: Program::new(gl, &[SKY_VS], &[SKY_FS])?,
                layers: [layer(gl)?, layer(gl)?],
                axes: stream(gl, true)?,
                grid: stream(gl, true)?,
                empty: gl.create_vertex_array()?,
                sorted: None,
                skins: None,
                lit: None,
                shadow: None,
                no_shadows: false,
            };
            upload(gl, &mut r.axes, &axes, LINE_WORDS);
            upload(gl, &mut r.grid, &grid, LINE_WORDS);
            Ok(r)
        }
    }

    /// `target` is the framebuffer to draw into, `area` the viewport in it.
    pub fn paint(
        &mut self,
        gl: &glow::Context,
        scenes: [&Scene; 2],
        view: &View,
        scale: f32,
        target: Option<glow::Framebuffer>,
        area: [i32; 4],
    ) {
        let s = &view.style;
        // SAFETY: called from egui's paint callback, with the context current.
        unsafe {
            for (l, scene) in self.layers.iter_mut().zip(scenes) {
                if l.rev != scene.rev {
                    let [tris, lines] = scene.changed(l.rev).map_or([None, None], |c| c.map(Some));
                    refresh(gl, &mut l.tris, &scene.tris, TRI_WORDS, tris);
                    refresh(gl, &mut l.lines, &scene.lines, LINE_WORDS, lines);
                    (l.rev, l.clear) = (scene.rev, !scene.clear.is_empty());
                }
            }
            self.dress(gl, &scenes[0].materials);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::BLEND);
            let faces = s.face != FaceStyle::Wireframe;
            // With X-ray there are no shadows.
            let casting = view.sun.as_ref().and_then(|s| s.shadows).filter(|_| faces && !s.xray);
            let casting = casting.filter(|c| self.cast(gl, scenes, view.eye, c, target, area));
            if casting.is_none()
                && let Some(s) = self.shadow.take()
            {
                gl.delete_framebuffer(s.fbo);
                gl.delete_texture(s.map);
            }

            gl.disable(glow::DEPTH_TEST);
            if view.backdrop {
                self.backdrop(gl, view);
            }
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            if faces {
                self.faces(gl, scenes, view, scale, casting.as_ref());
            }
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            if let (Some(c), Some(lit), Some(sun)) = (casting, &mut self.lit, &view.sun)
                && let Some(area) = c.ground
                // Seen from below the ground would cover the model.
                && (view.eye.w == 0.0 || view.eye.z > 0.0)
            {
                let p = &mut lit.ground;
                gl.use_program(Some(p.id));
                p.set(gl, "mvp", &view.mvp.to_cols_array());
                p.set(gl, "area", &area.to_array());
                p.set(gl, "pull", &[view.pull]);
                p.set(gl, "strength", &[(1.0 - sun.dark) * 0.75]);
                p.fog(gl, view.fog, view.depth);
                shadow_uniforms(gl, p, &c);
                gl.bind_vertex_array(Some(self.empty));
                gl.depth_mask(false);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            self.wires(gl, view, scale);
            gl.depth_mask(true);
            gl.bind_vertex_array(None);
            gl.disable(glow::DEPTH_TEST);
        }
    }

    unsafe fn backdrop(&mut self, gl: &glow::Context, view: &View) {
        let (s, p) = (&view.style, &mut self.sky);
        let mut low = rgb(if s.ground_on { s.ground } else { s.background });
        let (mut horizon, mut high) = (rgb(s.background), rgb(s.background));
        // Parallel lines of sight have no horizon to put a sky above.
        if view.eye.w == 0.0 {
            low = high;
        } else if s.sky_on {
            high = rgb(s.sky);
            // Hazy where it meets the ground, the more so the lighter the style.
            horizon = high.lerp(Vec3::ONE, 0.55 * rgb(s.background).element_sum() / 3.0);
        }
        unsafe {
            gl.use_program(Some(p.id));
            for (name, v) in ["mid", "right", "up"].into_iter().zip(view.rays) {
                p.set(gl, name, &v.to_array());
            }
            for (name, v) in [("low", low), ("horizon", horizon), ("high", high)] {
                p.set(gl, name, &v.to_array());
            }
            gl.bind_vertex_array(Some(self.empty));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    unsafe fn faces(
        &mut self,
        gl: &glow::Context,
        scenes: [&Scene; 2],
        view: &View,
        scale: f32,
        casting: Option<&Casting>,
    ) {
        let s = &view.style;
        let p = match (casting.filter(|c| c.on_faces), &mut self.lit) {
            (Some(c), Some(lit)) => {
                // SAFETY: see `paint`; so for the rest.
                unsafe {
                    gl.use_program(Some(lit.mesh.id));
                    shadow_uniforms(gl, &mut lit.mesh, c);
                }
                &mut lit.mesh
            }
            _ => &mut self.mesh,
        };
        unsafe {
            gl.use_program(Some(p.id));
            p.set(gl, "mvp", &view.mvp.to_cols_array());
            p.set(gl, "light", &view.light.to_array());
            for (name, c) in [("front", s.front), ("back", s.back), ("paper", s.background), ("select", SELECT)] {
                p.set(gl, name, &rgb(c).to_array());
            }
            let sun = view.sun.as_ref();
            p.set(gl, "sun", &sun.map_or(Vec3::Z, |s| s.dir).to_array());
            p.set(gl, "sunk", &sun.map_or([0.0; 3], |s| [s.light, s.dark, 1.0]));
            p.set(gl, "alpha", &[if s.xray { 0.6 } else { 1.0 }]);
            p.set(gl, "dots", &[scale.round().max(1.0)]);
            p.set(gl, "pull", &[view.pull]);
            p.fog(gl, view.fog, view.depth);
            let mode = match s.face {
                FaceStyle::HiddenLine => 1,
                FaceStyle::Monochrome => 2,
                _ => 0,
            };
            p.set_int(gl, "mode", mode);
            p.set_int(gl, "skin", 1);
            let skins = self.skins.as_ref().filter(|k| k.map.is_some() && s.face != FaceStyle::Shaded);
            p.set(gl, "skins", &[skins.map_or(0.0, |k| k.of.textured().count().min(LAYERS) as f32)]);
            let draw = |layers: &[Layer; 2]| {
                // Surroundings yield to coplanar faces of the active model.
                gl.polygon_offset(0.0, 8.0);
                gl.enable(glow::POLYGON_OFFSET_FILL);
                for l in layers.iter().rev() {
                    gl.bind_vertex_array(Some(l.tris.vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, l.tris.count);
                    gl.disable(glow::POLYGON_OFFSET_FILL);
                }
            };
            let clear = self.layers.iter().any(|l| l.clear);
            if !s.xray {
                draw(&self.layers);
            } else {
                // Depth alone: for telling edges in front from those behind, and what is nearest
                // at each point. That goes on top of the rest by itself, since the order of whole
                // faces is a guess where they are long or round.
                gl.color_mask(false, false, false, false);
                draw(&self.layers);
                gl.color_mask(true, true, true, true);
                gl.depth_func(glow::GREATER);
                self.sorted(gl, scenes, view.eye, true, false);
                gl.depth_func(glow::LEQUAL);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
                gl.depth_mask(false);
                draw(&self.layers);
                gl.depth_mask(true);
                gl.disable(glow::BLEND);
                if clear {
                    // Set back as the surroundings were, which are not to be drawn again.
                    gl.enable(glow::POLYGON_OFFSET_FILL);
                    gl.depth_func(glow::LESS);
                    self.sorted(gl, scenes, view.eye, true, false);
                    gl.disable(glow::POLYGON_OFFSET_FILL);
                    gl.depth_func(glow::LEQUAL);
                }
            }
            if !s.xray && clear {
                // Without their colours they are solid like all others.
                self.sorted(gl, scenes, view.eye, false, mode != 0);
            }
        }
    }

    /// Blends faces over what is there, the farthest first, with the program in use: all
    /// of them, or those that are clear by themselves. `solid` ones cover instead.
    unsafe fn sorted(&mut self, gl: &glow::Context, scenes: [&Scene; 2], eye: Vec4, all: bool, solid: bool) {
        unsafe {
            let Some(sorted) = Sorted::ready(&mut self.sorted, gl, scenes, eye, all) else { return };
            if !solid {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            }
            gl.depth_mask(solid);
            gl.bind_vertex_array(Some(sorted.stream.vao));
            gl.draw_elements(glow::TRIANGLES, sorted.stream.count, glow::UNSIGNED_INT, 0);
            gl.disable(glow::BLEND);
            gl.depth_mask(true);
        }
    }

    /// Brings the pictures up to date and binds them.
    unsafe fn dress(&mut self, gl: &glow::Context, all: &Arc<Materials>) {
        unsafe {
            if self.skins.as_ref().is_none_or(|k| !Arc::ptr_eq(&k.of, all)) {
                let old = self.skins.take();
                let map = match old {
                    // Only a name or a size changed.
                    Some(k) if k.of.textured().map(picture).eq(all.textured().map(picture)) => k.map,
                    old => {
                        old.and_then(|k| k.map).into_iter().for_each(|t| gl.delete_texture(t));
                        skins(gl, all)
                    }
                };
                self.skins = Some(Skins { of: all.clone(), map });
            }
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, self.skins.as_ref().and_then(|k| k.map));
            gl.active_texture(glow::TEXTURE0);
        }
    }

    unsafe fn wires(&mut self, gl: &glow::Context, view: &View, scale: f32) {
        let (s, p) = (&view.style, &mut self.wire);
        unsafe {
            gl.use_program(Some(p.id));
            p.fog(gl, None, view.depth);
            p.set(gl, "mvp", &view.guides.to_cols_array());
            p.set(gl, "size", &view.size);
            p.set(gl, "scale", &[scale]);
            p.set(gl, "pull", &[view.pull]);
            p.set(gl, "eye", &view.eye.to_array());
            p.set(gl, "ink", &rgb(s.edge).to_array());
            p.set(gl, "paper", &rgb(s.background).to_array());
            p.set(gl, "thin", &[if s.edges { 1.1 } else { 0.0 }]);
            p.set(gl, "outline", &[if s.profiles { s.profile_width } else { 0.0 }]);
            p.set(gl, "run_on", &[if s.extensions { s.extension } else { 0.0 }]);
            p.set(gl, "tips", &[if s.endpoints { 1.2 } else { 0.0 }]);
            p.set(gl, "cue", &if s.depth_cue { view.extent } else { [0.0; 2] });
            p.set(gl, "by_axis", &[s.by_axis as u8 as f32]);
            p.set(gl, "axis", &view.axes_along.to_cols_array());
            p.set(gl, "stray", &[if s.jitter { STRAY } else { 0.0 }]);
            p.set(gl, "stroke", &[0.0]);
            p.set(gl, "dash", &[0.0; 2]);
            p.set(gl, "fade", &[1.0]);
            // Grid and axes sit just behind faces lying on the ground, and below every edge.
            p.set(gl, "bias", &[-2.0]);
            gl.depth_mask(false);
            for (g, on) in [(&self.grid, view.grid), (&self.axes, view.axes)] {
                if on {
                    gl.bind_vertex_array(Some(g.vao));
                    gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, g.count);
                }
            }
            if !view.lines {
                return;
            }
            p.fog(gl, view.fog, view.depth);
            p.set(gl, "mvp", &view.mvp.to_cols_array());
            p.set(gl, "bias", &[1.0]);
            let layers = self.layers.iter().rev().map(|l| &l.lines);
            if (s.back_edges || s.xray) && s.face != FaceStyle::Wireframe {
                p.set(gl, "dash", &if s.back_edges { [7.0, 4.0] } else { [0.0; 2] });
                p.set(gl, "fade", &[if s.back_edges { 0.75 } else { 0.4 }]);
                gl.depth_func(glow::GREATER);
                for t in layers.clone() {
                    gl.bind_vertex_array(Some(t.vao));
                    gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, t.count);
                }
                gl.depth_func(glow::LEQUAL);
                p.set(gl, "dash", &[0.0; 2]);
                p.set(gl, "fade", &[1.0]);
            }
            gl.depth_mask(true);
            for i in 0..if s.jitter { STROKES } else { 1 } {
                p.set(gl, "stroke", &[i as f32]);
                for t in layers.clone() {
                    gl.bind_vertex_array(Some(t.vao));
                    gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, t.count);
                }
            }
        }
    }

    /// Brings the shadow map up to date; it depends on the model and the sun, not on the camera.
    unsafe fn cast(
        &mut self,
        gl: &glow::Context,
        scenes: [&Scene; 2],
        eye: Vec4,
        c: &Casting,
        target: Option<glow::Framebuffer>,
        area: [i32; 4],
    ) -> bool {
        if self.no_shadows {
            return false;
        }
        let revs = scenes.map(|s| s.rev);
        unsafe {
            if self.lit.is_none() || self.shadow.is_none() {
                match (Lit::new(gl), Shadow::new(gl)) {
                    (Ok(l), Ok(s)) => (self.lit, self.shadow) = (Some(l), Some(s)),
                    (l, s) => {
                        for e in [l.err(), s.err()].into_iter().flatten() {
                            eprintln!("no shadows: {e}");
                        }
                        self.no_shadows = true;
                        gl.bind_framebuffer(glow::FRAMEBUFFER, target);
                        return false;
                    }
                }
            }
            let (Some(lit), Some(shadow)) = (&mut self.lit, &mut self.shadow) else { return false };
            if shadow.drawn != Some((revs, *c)) {
                let clear = if self.layers.iter().any(|l| l.clear) { Sorted::ready(&mut self.sorted, gl, scenes, eye, false) } else { None };
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(shadow.fbo));
                gl.viewport(0, 0, MAP, MAP);
                gl.disable(glow::SCISSOR_TEST);
                gl.enable(glow::DEPTH_TEST);
                gl.depth_func(glow::LEQUAL);
                gl.depth_mask(true);
                gl.clear_depth_f32(1.0);
                gl.clear(glow::DEPTH_BUFFER_BIT);
                gl.enable(glow::POLYGON_OFFSET_FILL);
                gl.polygon_offset(1.5, 4.0);
                gl.use_program(Some(lit.cast.id));
                lit.cast.set(gl, "to_map", &c.matrix.to_cols_array());
                for l in &self.layers {
                    gl.bind_vertex_array(Some(l.tris.vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, l.tris.count);
                }
                if let Some(s) = clear {
                    gl.bind_vertex_array(Some(s.stream.vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, s.stream.count);
                }
                gl.disable(glow::POLYGON_OFFSET_FILL);
                gl.enable(glow::SCISSOR_TEST);
                gl.bind_framebuffer(glow::FRAMEBUFFER, target);
                gl.viewport(area[0], area[1], area[2], area[3]);
                shadow.drawn = Some((revs, *c));
            }
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(shadow.map));
            true
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        // SAFETY: called from eframe's exit hook, with the context current.
        unsafe {
            let lit = self.lit.take().map(|l| [l.mesh, l.ground, l.cast]);
            for p in lit.iter().flatten().chain([&self.mesh, &self.wire, &self.sky]) {
                gl.delete_program(p.id);
            }
            let sorted = self.sorted.take();
            let streams = self.layers.iter().flat_map(|l| [&l.tris, &l.lines]).chain([&self.axes, &self.grid]);
            for s in streams.chain(sorted.iter().map(|s| &s.stream)) {
                gl.delete_vertex_array(s.vao);
                gl.delete_buffer(s.vbo);
            }
            if let Some(s) = sorted {
                gl.delete_buffer(s.order);
            }
            if let Some(t) = self.skins.take().and_then(|k| k.map) {
                gl.delete_texture(t);
            }
            if let Some(s) = self.shadow.take() {
                gl.delete_framebuffer(s.fbo);
                gl.delete_texture(s.map);
            }
            gl.delete_vertex_array(self.empty);
        }
    }
}

unsafe fn shadow_uniforms(gl: &glow::Context, p: &mut Program, c: &Casting) {
    unsafe {
        p.set_int(gl, "map", 0);
        p.set(gl, "to_map", &c.matrix.to_cols_array());
        p.set(gl, "texel", &[c.texel]);
    }
}

impl Lit {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            Ok(Self {
                mesh: Program::new(gl, &[MESH_VS], &["#define SHADOWS\n", SHADOW_GLSL, MESH_FS])?,
                ground: Program::new(gl, &[GROUND_VS], &[SHADOW_GLSL, GROUND_FS])?,
                cast: Program::new(gl, &[CAST_VS], &[CAST_FS])?,
            })
        }
    }
}

impl Shadow {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let (map, fbo) = (gl.create_texture()?, gl.create_framebuffer()?);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(map));
            // Sized storage would need OpenGL 4.2.
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::DEPTH_COMPONENT24 as i32,
                MAP,
                MAP,
                0,
                glow::DEPTH_COMPONENT,
                glow::UNSIGNED_INT,
                glow::PixelUnpackData::Slice(None),
            );
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE),
                (glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(map), 0);
            gl.draw_buffers(&[glow::NONE]);
            gl.read_buffer(glow::NONE);
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                Ok(Self { fbo, map, drawn: None })
            } else {
                gl.delete_framebuffer(fbo);
                gl.delete_texture(map);
                Err("the depth framebuffer is incomplete".into())
            }
        }
    }
}

impl Sorted {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let s = Self {
                stream: stream(gl, false)?,
                order: gl.create_buffer()?,
                data: vec![],
                revs: [u64::MAX; 2],
                all: false,
                from: Vec4::ZERO,
            };
            gl.bind_vertex_array(Some(s.stream.vao));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(s.order));
            gl.bind_vertex_array(None);
            Ok(s)
        }
    }
    unsafe fn ready<'a>(me: &'a mut Option<Self>, gl: &glow::Context, scenes: [&Scene; 2], eye: Vec4, all: bool) -> Option<&'a Self> {
        unsafe {
            if me.is_none() {
                *me = Self::new(gl).ok();
            }
            let s = me.as_mut()?;
            s.update(gl, scenes, eye, all);
            Some(s)
        }
    }
    unsafe fn update(&mut self, gl: &glow::Context, scenes: [&Scene; 2], eye: Vec4, all: bool) {
        let revs = scenes.map(|s| s.rev);
        let same = self.revs == revs && self.all == all;
        if same && self.from == eye {
            return;
        }
        unsafe {
            if !same {
                self.data.clear();
                // The active model last, so that it wins where faces coincide.
                for s in [scenes[1], scenes[0]] {
                    self.data.extend_from_slice(if all { &s.tris } else { &[] });
                    self.data.extend_from_slice(&s.clear);
                }
                upload(gl, &mut self.stream, &self.data, TRI_WORDS);
            }
            let order = far_to_near(&self.data, eye);
            gl.bind_vertex_array(Some(self.stream.vao));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&order), glow::STREAM_DRAW);
            gl.bind_vertex_array(None);
        }
        (self.revs, self.all, self.from) = (revs, all, eye);
    }
}

/// Vertex indices of the triangles in `tris`, farthest first. Those of one flat face stay
/// together, as their borders would show where something lies between them.
pub fn far_to_near(tris: &[u32], eye: Vec4) -> Vec<u32> {
    let tri = TRI_WORDS * 3;
    // Where each face begins, its middle times its area, and that.
    let mut faces: Vec<(u32, Vec3, f32)> = vec![];
    let mut plane = (Vec3::ZERO, Vec3::ZERO);
    for (i, t) in tris.chunks_exact(tri).enumerate() {
        let v: [Vec3; 3] = std::array::from_fn(|k| Vec3::from_array(std::array::from_fn(|j| f32::from_bits(t[k * TRI_WORDS + j]))));
        let n = (v[1] - v[0]).cross(v[2] - v[0]);
        let (area, n, mid) = (n.length(), n.normalize_or_zero(), (v[0] + v[1] + v[2]) / 3.0);
        let goes_on = n.dot(plane.0) > 0.999_99 && v.iter().all(|p| (*p - plane.1).dot(plane.0).abs() < 1e-5 * (1.0 + p.abs().max_element()));
        match faces.last_mut() {
            Some(f) if goes_on => (f.1, f.2) = (f.1 + mid * area, f.2 + area),
            _ => {
                faces.push((i as u32, mid * area, area));
                plane = (n, v[0]);
            }
        }
    }
    let mut keys: Vec<(u32, u32)> = faces
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mid = f.1 / f.2.max(f32::MIN_POSITIVE);
            // Larger is nearer, along the view in parallel projection.
            let d = if eye.w > 0.0 { -mid.distance_squared(eye.truncate()) } else { mid.dot(eye.truncate()) };
            // Order-preserving map from floats to integers.
            let b = d.to_bits();
            (if b >> 31 == 1 { !b } else { b | 1 << 31 }, i as u32)
        })
        .collect();
    keys.sort_unstable();
    let end = |i: u32| faces.get(i as usize + 1).map_or((tris.len() / tri) as u32, |f| f.0);
    keys.into_iter().flat_map(|(_, i)| faces[i as usize].0 * 3..end(i) * 3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{dvec3, vec4};

    #[test]
    fn shadow_map_holds_the_model_and_its_ground_shadow() {
        let b = (dvec3(1., 2., 0.), dvec3(3., 5., 4.));
        let sun = dvec3(-1., -1., 1.).normalize();
        let c = Casting::new(b, sun, true, true).unwrap();
        for p in corners(b) {
            let q = c.matrix.project_point3(p.as_vec3());
            assert!(q.abs().max_element() < 1.0, "{q}");
            // Nearer to the sun means a smaller depth, and everything on a ray shares a place on the map.
            let r = c.matrix.project_point3((p + sun).as_vec3());
            assert!(r.z < q.z && (r - q).truncate().length() < 1e-5);
        }
        // The top corner (3, 5, 4) throws its shadow to (7, 9).
        let g = c.ground.unwrap();
        assert!((g - vec4(1., 2., 7., 9.)).abs().max_element() < 0.05, "{g}");
        assert!(Casting::new(b, dvec3(1., 0., -0.1), true, true).is_none());
        assert!(Casting::new((b.0 - DVec3::Z * 9., b.1 - DVec3::Z * 9.), sun, true, true).unwrap().ground.is_none());
        assert!(Casting::new(b, DVec3::Z, true, true).unwrap().matrix.is_finite());
    }

    #[test]
    fn transparent_triangles_are_sorted() {
        let mut tris = vec![];
        for x in [2.0f32, -5.0, 9.0] {
            for y in [0.0f32, 1.0, 0.5] {
                tris.extend([x, y, y * y].map(f32::to_bits));
                tris.extend([0; TRI_WORDS - 3]);
            }
        }
        // Looking from x = 0 and from far left, and along +X.
        assert_eq!(far_to_near(&tris, vec4(0., 0., 0., 1.)), [6, 7, 8, 3, 4, 5, 0, 1, 2]);
        assert_eq!(far_to_near(&tris, vec4(-50., 0., 0., 1.)), [6, 7, 8, 0, 1, 2, 3, 4, 5]);
        assert_eq!(far_to_near(&tris, vec4(-1., 0., 0., 0.)), [6, 7, 8, 0, 1, 2, 3, 4, 5]);

        // The halves of a long wall stay together although something stands beside one of them.
        let mut tris = vec![];
        for p in [[[0., 0., 0.], [9., 0., 0.], [9., 0., 1.]], [[0., 0., 0.], [9., 0., 1.], [0., 0., 1.]], [[4., 1., 0.], [5., 1., 0.], [5., 1., 1.0f32]]] {
            for v in p {
                tris.extend(v.map(f32::to_bits));
                tris.extend([0; TRI_WORDS - 3]);
            }
        }
        assert_eq!(far_to_near(&tris, vec4(0., 3., 0., 1.)), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    }
}
