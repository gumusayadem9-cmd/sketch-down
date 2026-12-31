//! OpenGL renderer. Buffers are uploaded only when the scene changes.

use crate::model::Model;
use eframe::glow::{self, HasContext};
use glam::{DVec3, Mat4, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Edge(u32),
    Face(u32),
}

/// CPU-side scene: packed vertex streams plus triangles for picking.
#[derive(Default)]
pub struct Scene {
    pub rev: u64,
    /// position, normal, rgba (a = 255 when painted)
    tris: Vec<u32>,
    /// start, end, rgba, width
    lines: Vec<u32>,
    /// Known only for closed solids.
    pub volume: Option<f64>,
    pub pick: Vec<(u32, [DVec3; 3])>,
}

fn rgba(c: [u8; 4]) -> u32 {
    u32::from_ne_bytes(c)
}
fn push3(out: &mut Vec<u32>, p: Vec3) {
    out.extend(p.to_array().map(f32::to_bits));
}
fn line(out: &mut Vec<u32>, a: DVec3, b: DVec3, c: [u8; 4], w: f32) {
    push3(out, a.as_vec3());
    push3(out, b.as_vec3());
    out.extend([rgba(c), w.to_bits()]);
}

impl Scene {
    pub fn build(m: &Model, sel: &HashSet<Item>, rev: u64) -> Self {
        let mut s = Scene { rev, volume: m.volume(), ..Default::default() };
        // Average normals across soft edges.
        let mut smooth: HashMap<(u32, u32), DVec3> = HashMap::new();
        if m.edges().any(|(_, e)| e.soft) {
            for (e, fs) in m.edge_faces() {
                let e = m.edge(e).unwrap();
                if let (true, &[f, g]) = (e.soft, &fs[..]) {
                    for (x, y) in [(f, g), (g, f)] {
                        let (nx, ny) = (m.face(x).unwrap().n, m.face(y).unwrap().n);
                        for v in [e.a, e.b] {
                            *smooth.entry((x, v)).or_insert(nx) += ny * nx.dot(ny).signum();
                        }
                    }
                }
            }
        }
        for (i, f) in m.faces() {
            let picked = sel.contains(&Item::Face(i));
            let mut c = f.color.map_or([0, 0, 0, 0], |c| [c[0], c[1], c[2], 255]);
            if picked {
                let b = f.color.unwrap_or([235, 236, 238]);
                let mix = |a: u8, t: u16| ((a as u16 * 2 + t * 3) / 5) as u8;
                c = [mix(b[0], 70), mix(b[1], 140), mix(b[2], 255), 255];
            }
            for t in m.triangles(f) {
                s.pick.push((i, t.map(|v| m.v(v))));
                for v in t {
                    push3(&mut s.tris, m.v(v).as_vec3());
                    push3(&mut s.tris, smooth.get(&(i, v)).map_or(f.n, |n| n.normalize_or(f.n)).as_vec3());
                    s.tris.push(rgba(c));
                }
            }
        }
        for (i, e) in m.edges() {
            let picked = sel.contains(&Item::Edge(i));
            if e.soft && !picked {
                continue;
            }
            let (c, w) = if picked { ([20, 100, 255, 255], 3.0) } else { ([28, 30, 34, 255], 1.4) };
            line(&mut s.lines, m.v(e.a), m.v(e.b), c, w);
        }
        s
    }

    pub fn raycast(&self, ray: &crate::geom::Ray, skip: impl Fn(u32) -> bool) -> Option<(f64, u32)> {
        let mut best: Option<(f64, u32)> = None;
        for (f, [a, b, c]) in &self.pick {
            if let Some(t) = ray.triangle(*a, *b, *c)
                && best.is_none_or(|x| t < x.0)
                && !skip(*f)
            {
                best = Some((t, *f));
            }
        }
        best
    }
}

/// Per-frame parameters, detached from the app so the paint callback can own them.
pub struct View {
    pub mvp: Mat4,
    pub light: Vec3,
    pub size: [f32; 2],
    pub grid: bool,
    /// Clip-space depth of two pixels: lines are drawn that much in front of faces.
    pub pull: f32,
}

struct Stream {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    count: i32,
}

pub struct Renderer {
    mesh: glow::Program,
    wire: glow::Program,
    tris: Stream,
    lines: Stream,
    guides: Stream,
    rev: u64,
}

const MESH_VS: &str = "
layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec4 c;
uniform mat4 mvp; out vec3 vn; out vec4 vc;
void main(){ gl_Position = mvp*vec4(p,1.0); vn=n; vc=c; }";
const MESH_FS: &str = "
in vec3 vn; in vec4 vc; uniform vec3 light; out vec4 o;
void main(){
  vec3 base = gl_FrontFacing ? vec3(0.955,0.955,0.94) : vec3(0.62,0.68,0.78);
  if (vc.a > 0.5) base = vc.rgb;
  vec3 n = normalize(gl_FrontFacing ? vn : -vn);
  float k = 0.62 + 0.30*max(dot(n,light),0.0) + 0.08*n.z;
  o = vec4(base*k, 1.0);
}";
const WIRE_VS: &str = "
layout(location=0) in vec3 a; layout(location=1) in vec3 b; layout(location=2) in vec4 c; layout(location=3) in float w;
uniform mat4 mvp; uniform vec2 size; uniform float scale; uniform float bias; uniform float pull; out vec4 vc; out float off; flat out float half_w;
void main(){
  vec4 p = mvp*vec4(a,1.0), q = mvp*vec4(b,1.0);
  float dp = p.z+p.w, dq = q.z+q.w;
  if (dp < 0.0 && dq > 0.0) p = mix(p, q, dp/(dp-dq)+1e-5);
  else if (dq < 0.0 && dp > 0.0) q = mix(q, p, dq/(dq-dp)+1e-5);
  vec2 d = (q.xy/q.w - p.xy/p.w)*size;
  d = length(d) > 1e-6 ? normalize(d) : vec2(1.0,0.0);
  vec2 side = vec2(-d.y,d.x) * ((gl_VertexID & 1) == 0 ? -1.0 : 1.0);
  bool end = gl_VertexID >= 2;
  vec4 r = end ? q : p;
  // One extra pixel on each side leaves room for the antialiased falloff.
  half_w = 0.5*w*scale;
  off = (half_w + 1.0) * ((gl_VertexID & 1) == 0 ? -1.0 : 1.0);
  r.xy += (side*(half_w + 1.0) + (end ? d : -d)*half_w*0.5) * 2.0 / size * r.w;
  r.z -= bias*(pull + 5e-7*r.w);
  if (dp < 0.0 && dq < 0.0) r = vec4(2.0,2.0,2.0,1.0);
  gl_Position = r; vc = c;
}";
const WIRE_FS: &str = "
in vec4 vc; in float off; flat in float half_w; out vec4 o;
void main(){
  float a = vc.a * clamp(half_w + 0.5 - abs(off), 0.0, 1.0);
  if (a < 0.004) discard;
  o = vec4(vc.rgb*a, a);
}";

/// # Safety
/// The GL context must be current.
unsafe fn program(gl: &glow::Context, vs: &str, fs: &str) -> Result<glow::Program, String> {
    unsafe {
        let head = if gl.version().is_embedded {
            "#version 300 es\nprecision highp float; precision highp int;\n"
        } else {
            "#version 330 core\n"
        };
        let p = gl.create_program()?;
        for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, &format!("{head}{src}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
            gl.attach_shader(p, s);
            gl.delete_shader(s);
        }
        gl.link_program(p);
        if gl.get_program_link_status(p) { Ok(p) } else { Err(gl.get_program_info_log(p)) }
    }
}

/// Attribute layout: vec3, vec3, rgba8 and optionally a float.
unsafe fn stream(gl: &glow::Context, instanced: bool) -> Result<Stream, String> {
    unsafe {
        let (vao, vbo) = (gl.create_vertex_array()?, gl.create_buffer()?);
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        let stride = if instanced { 32 } else { 28 };
        gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
        gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, 12);
        gl.vertex_attrib_pointer_f32(2, 4, glow::UNSIGNED_BYTE, true, stride, 24);
        if instanced {
            gl.vertex_attrib_pointer_f32(3, 1, glow::FLOAT, false, stride, 28);
        }
        for i in 0..if instanced { 4 } else { 3 } {
            gl.enable_vertex_attrib_array(i);
            gl.vertex_attrib_divisor(i, instanced as u32);
        }
        gl.bind_vertex_array(None);
        Ok(Stream { vao, vbo, count: 0 })
    }
}

unsafe fn upload(gl: &glow::Context, s: &mut Stream, data: &[u32], words: usize) {
    unsafe {
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(s.vbo));
        let bytes = std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), std::mem::size_of_val(data));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::DYNAMIC_DRAW);
        s.count = (data.len() / words) as i32;
    }
}

impl Renderer {
    pub fn new(gl: &Arc<glow::Context>) -> Result<Self, String> {
        let mut g = vec![];
        const R: i32 = 25;
        for i in -R..=R {
            let c = if i % 5 == 0 { [120, 130, 145, 90] } else { [130, 140, 155, 45] };
            let (t, r) = (i as f64, R as f64);
            line(&mut g, DVec3::new(t, -r, 0.), DVec3::new(t, r, 0.), c, 1.0);
            line(&mut g, DVec3::new(-r, t, 0.), DVec3::new(r, t, 0.), c, 1.0);
        }
        for (d, c) in [(DVec3::X, [214, 48, 49]), (DVec3::Y, [30, 150, 70]), (DVec3::Z, [40, 90, 220])] {
            line(&mut g, DVec3::ZERO, d * 1000.0, [c[0], c[1], c[2], 255], 1.6);
            line(&mut g, DVec3::ZERO, d * -1000.0, [c[0], c[1], c[2], 90], 1.0);
        }
        // SAFETY: called from eframe's creation hook, with the context current.
        unsafe {
            let mut r = Self {
                mesh: program(gl, MESH_VS, MESH_FS)?,
                wire: program(gl, WIRE_VS, WIRE_FS)?,
                tris: stream(gl, false)?,
                lines: stream(gl, true)?,
                guides: stream(gl, true)?,
                rev: u64::MAX,
            };
            upload(gl, &mut r.guides, &g, 8);
            Ok(r)
        }
    }

    pub fn paint(&mut self, gl: &glow::Context, scene: &Scene, view: &View, scale: f32) {
        // SAFETY: called from egui's paint callback, with the context current.
        unsafe {
            if self.rev != scene.rev {
                upload(gl, &mut self.tris, &scene.tris, 7);
                upload(gl, &mut self.lines, &scene.lines, 8);
                self.rev = scene.rev;
            }
            let mvp = view.mvp.to_cols_array();
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.disable(glow::CULL_FACE);

            gl.disable(glow::BLEND);
            gl.use_program(Some(self.mesh));
            gl.uniform_matrix_4_f32_slice(gl.get_uniform_location(self.mesh, "mvp").as_ref(), false, &mvp);
            let l = view.light;
            gl.uniform_3_f32(gl.get_uniform_location(self.mesh, "light").as_ref(), l.x, l.y, l.z);
            gl.bind_vertex_array(Some(self.tris.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, self.tris.count);

            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.wire));
            let u = |n: &str| gl.get_uniform_location(self.wire, n);
            gl.uniform_matrix_4_f32_slice(u("mvp").as_ref(), false, &mvp);
            gl.uniform_2_f32(u("size").as_ref(), view.size[0], view.size[1]);
            gl.uniform_1_f32(u("scale").as_ref(), scale);
            gl.uniform_1_f32(u("bias").as_ref(), 1.0);
            gl.uniform_1_f32(u("pull").as_ref(), view.pull);
            gl.bind_vertex_array(Some(self.lines.vao));
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, self.lines.count);
            // Grid and axes sit just behind faces lying on the ground.
            gl.depth_mask(false);
            gl.uniform_1_f32(u("bias").as_ref(), -2.0);
            gl.bind_vertex_array(Some(self.guides.vao));
            let n = if view.grid { self.guides.count } else { 0 };
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, n);
            gl.depth_mask(true);
            gl.bind_vertex_array(None);
            gl.disable(glow::DEPTH_TEST);
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        // SAFETY: called from eframe's exit hook, with the context current.
        unsafe {
            gl.delete_program(self.mesh);
            gl.delete_program(self.wire);
            for s in [&self.tris, &self.lines, &self.guides] {
                gl.delete_vertex_array(s.vao);
                gl.delete_buffer(s.vbo);
            }
        }
    }
}
