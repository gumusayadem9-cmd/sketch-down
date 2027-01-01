//! COLLADA 1.4. SketchUp's files come out as they went in: definitions become
//! components, polygons keep their holes, and a face written once for each side is one face.

use super::{Beside, MOST_DEFS, MOST_DEPTH, MOST_FACES, MOST_VERTS, Progress, Raw, RawDef, RawFace, RawLine, RawMaterial, Trouble, Up, unescape};
use glam::{DAffine3, DMat3, DMat4, DQuat, DVec2, DVec3};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::HashMap;
use std::rc::Rc;

type Xml<'a> = Node<'a, 'a>;

/// Elements are compared without their namespace, which some programs leave out.
fn child<'a>(n: Xml<'a>, name: &str) -> Option<Xml<'a>> {
    children(n, name).next()
}
fn children<'a>(n: Xml<'a>, name: &str) -> impl Iterator<Item = Xml<'a>> {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}
fn numbers(n: Xml) -> Vec<f64> {
    words(n).map(|w| w.parse().unwrap_or(f64::NAN)).collect()
}
fn words<'a>(n: Xml<'a>) -> impl Iterator<Item = &'a str> {
    n.children().filter_map(|c| c.text().filter(|_| c.is_text())).flat_map(str::split_ascii_whitespace)
}
/// "#ID4" → "ID4"
fn link(s: Option<&str>) -> &str {
    s.unwrap_or_default().trim().trim_start_matches('#')
}

/// A list of vectors.
struct Source {
    values: Vec<f64>,
    offset: usize,
    stride: usize,
}

impl Source {
    fn get(&self, i: usize, k: usize) -> Option<f64> {
        self.values.get(i.checked_mul(self.stride)?.checked_add(self.offset + k)?).copied()
    }
    fn vec3(&self, i: usize) -> Option<DVec3> {
        Some(DVec3::new(self.get(i, 0)?, self.get(i, 1)?, self.get(i, 2)?))
    }
}

/// Faces and lines of a geometry, with the names its materials have inside it.
#[derive(Default)]
struct Mesh {
    name: String,
    verts: Vec<DVec3>,
    /// The material is a number in `symbols`.
    faces: Vec<RawFace>,
    symbols: Vec<String>,
    lines: Vec<Vec<u32>>,
}

struct Reader<'a> {
    ids: HashMap<&'a str, Xml<'a>>,
    beside: &'a Beside,
    progress: &'a Progress,
    raw: Raw,
    meshes: HashMap<&'a str, Option<Rc<Mesh>>>,
    /// Geometry with its materials chosen → definition.
    shapes: HashMap<(&'a str, Vec<Option<u32>>), usize>,
    /// Library nodes → definition and place; `None` while in the making.
    nodes: HashMap<&'a str, Option<(usize, DAffine3)>>,
    materials: HashMap<&'a str, Option<u32>>,
    faces: usize,
    size: usize,
}

/// How deep elements are nested, without building anything.
fn depth(text: &str) -> usize {
    let (b, mut now, mut most) = (text.as_bytes(), 0usize, 0);
    for i in memchr(b, b'<') {
        match b.get(i + 1) {
            Some(b'/') => now = now.saturating_sub(1),
            Some(b'?' | b'!') | None => {}
            Some(_) => {
                now += 1;
                most = most.max(now);
                // `<a/>` closes itself.
                let end = b[i..].iter().position(|c| *c == b'>').unwrap_or(0);
                if end > 0 && b[i + end - 1] == b'/' {
                    now -= 1;
                }
            }
        }
    }
    most
}
fn memchr(b: &[u8], c: u8) -> impl Iterator<Item = usize> + '_ {
    b.iter().enumerate().filter(move |x| *x.1 == c).map(|x| x.0)
}

pub fn read(b: &[u8], beside: &Beside, p: &Progress) -> Result<Raw, Trouble> {
    let text = std::str::from_utf8(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).map_err(|_| Trouble::Damaged)?;
    if depth(text) > 1000 {
        return Err(Trouble::Damaged);
    }
    p.at(50, 1000)?;
    // No document types, and so no entities that could unfold.
    let options = ParsingOptions { allow_dtd: false, nodes_limit: 20_000_000, ..ParsingOptions::default() };
    let doc = Document::parse_with_options(text, options).map_err(|_| Trouble::Damaged)?;
    let root = doc.root_element();
    if root.tag_name().name() != "COLLADA" {
        return Err(Trouble::Damaged);
    }
    let ids = root.descendants().filter_map(|n| Some((n.attribute("id")?, n))).collect();
    let mut r = Reader {
        ids,
        beside,
        progress: p,
        raw: Raw::default(),
        meshes: HashMap::new(),
        shapes: HashMap::new(),
        nodes: HashMap::new(),
        materials: HashMap::new(),
        faces: 0,
        size: text.len(),
    };
    if let Some(a) = child(root, "asset") {
        // Without a unit it is the metre.
        let unit = child(a, "unit").and_then(|u| u.attribute("meter")?.trim().parse::<f64>().ok());
        r.raw.unit = Some(unit.filter(|u| (1e-9..=1e9).contains(u)).unwrap_or(1.0));
        r.raw.up = match child(a, "up_axis").and_then(|u| u.text()).map(str::trim) {
            Some("Z_UP") => Up::Z,
            Some("X_UP") => Up::X,
            _ => Up::Y,
        };
        let tool = a.descendants().find(|n| n.tag_name().name() == "authoring_tool").and_then(|n| n.text());
        r.raw.edges_known = tool == Some("sketch-down");
    } else {
        (r.raw.unit, r.raw.up) = (Some(1.0), Up::Y);
    }
    r.raw.defs.push(RawDef::default());
    let scene = child(root, "scene").and_then(|s| child(s, "instance_visual_scene"));
    let scene = scene.and_then(|s| r.ids.get(link(s.attribute("url"))).copied());
    let scene = scene.or_else(|| child(root, "library_visual_scenes").and_then(|l| child(l, "visual_scene")));
    let top: Vec<Xml> = scene.iter().flat_map(|s| children(*s, "node")).collect();
    let mut items = vec![];
    for n in top {
        // SketchUp puts loose geometry and everything else into one node of this name.
        if n.attribute("name") == Some("SketchUp") || scene.is_some_and(|s| children(s, "node").count() == 1) {
            let at = placement(n, &mut r.raw);
            let def = r.content(n, 0)?;
            if at == DAffine3::IDENTITY && r.raw.defs[0].faces.is_empty() && r.raw.defs[0].lines.is_empty() {
                items.extend(def.insts.iter().copied());
                (r.raw.defs[0].verts, r.raw.defs[0].faces, r.raw.defs[0].lines) = (def.verts, def.faces, def.lines);
            } else {
                items.push((r.add(def)?, at));
            }
        } else {
            items.extend(r.node(n, 0)?);
        }
    }
    r.raw.defs[0].insts = items;
    Ok(r.raw)
}

fn placement(n: Xml, raw: &mut Raw) -> DAffine3 {
    let mut xf = DAffine3::IDENTITY;
    for c in n.children().filter(Xml::is_element) {
        let name = c.tag_name().name();
        if !matches!(name, "matrix" | "translate" | "rotate" | "scale" | "lookat" | "skew") {
            continue;
        }
        let v = numbers(c);
        let step = match (name, &v[..]) {
            ("matrix", m) if m.len() == 16 => DMat4::from_cols_slice(m).transpose(),
            ("translate", &[x, y, z]) => DMat4::from_translation(DVec3::new(x, y, z)),
            ("scale", &[x, y, z]) => DMat4::from_scale(DVec3::new(x, y, z)),
            ("rotate", &[x, y, z, a]) => match DVec3::new(x, y, z).try_normalize() {
                Some(axis) => DMat4::from_quat(DQuat::from_axis_angle(axis, a.to_radians())),
                None => continue,
            },
            ("lookat", l) if l.len() == 9 => {
                let at = |i| DVec3::new(l[i], l[i + 1], l[i + 2]);
                DMat4::look_at_rh(at(0), at(3), at(6)).inverse()
            }
            _ => {
                raw.skip(name);
                continue;
            }
        };
        xf *= DAffine3 { matrix3: DMat3::from_mat4(step), translation: step.w_axis.truncate() };
    }
    xf
}

impl<'a> Reader<'a> {
    fn add(&mut self, d: RawDef) -> Result<usize, Trouble> {
        if self.raw.defs.len() >= MOST_DEFS {
            return Err(Trouble::TooLarge);
        }
        self.raw.defs.push(d);
        Ok(self.raw.defs.len() - 1)
    }
    fn name(n: Xml) -> String {
        n.attribute("name").or(n.attribute("id")).unwrap_or_default().chars().take(100).collect()
    }
    /// A node as an instance of something. Nodes that only place one thing do not become groups.
    fn node(&mut self, n: Xml<'a>, depth: usize) -> Result<Option<(usize, DAffine3)>, Trouble> {
        let at = placement(n, &mut self.raw);
        let def = self.content(n, depth)?;
        if def.faces.is_empty() && def.lines.is_empty() {
            match def.insts[..] {
                [] => return Ok(None),
                [(d, xf)] => return Ok(Some((d, at * xf))),
                _ => {}
            }
        }
        Ok(Some((self.add(def)?, at)))
    }
    /// What is in a node: its own geometry, and the nodes within.
    fn content(&mut self, n: Xml<'a>, depth: usize) -> Result<RawDef, Trouble> {
        let mut def = RawDef { name: Self::name(n), ..RawDef::default() };
        if depth > MOST_DEPTH {
            self.raw.skip("too deeply nested");
            return Ok(def);
        }
        let shapes: Vec<Xml> = children(n, "instance_geometry").collect();
        let inner = children(n, "node").chain(children(n, "instance_node")).next().is_some();
        for (i, g) in shapes.iter().enumerate() {
            let Some(d) = self.shape(*g)? else { continue };
            if i == 0 && shapes.len() == 1 && inner {
                // Loose geometry beside groups is not a group itself.
                let s = &self.raw.defs[d];
                let lines = s.lines.iter().map(|l| RawLine { points: l.points.clone(), curve: l.curve }).collect();
                (def.verts, def.faces, def.lines) = (s.verts.clone(), s.faces.clone(), lines);
                self.count(def.faces.len())?;
            } else {
                def.insts.push((d, DAffine3::IDENTITY));
            }
        }
        for c in children(n, "instance_node") {
            def.insts.extend(self.library_node(link(c.attribute("url")), depth)?);
        }
        for c in children(n, "node") {
            def.insts.extend(self.node(c, depth + 1)?);
        }
        for _ in children(n, "instance_controller") {
            self.raw.skip("animated parts");
        }
        Ok(def)
    }
    fn library_node(&mut self, id: &'a str, depth: usize) -> Result<Option<(usize, DAffine3)>, Trouble> {
        if let Some(known) = self.nodes.get(id) {
            return Ok(*known);
        }
        let Some(&n) = self.ids.get(id).filter(|n| n.tag_name().name() == "node") else { return Ok(None) };
        self.nodes.insert(id, None);
        let made = self.node(n, depth + 1)?;
        if let Some((d, _)) = made {
            // A definition of its own for the name, unless the geometry was not used before.
            let def = &mut self.raw.defs[d];
            def.component = true;
            if let Some(name) = n.attribute("name") {
                def.name = name.chars().take(100).collect();
            }
        }
        self.nodes.insert(id, made);
        Ok(made)
    }
    fn count(&mut self, n: usize) -> Result<(), Trouble> {
        self.faces += n;
        if self.faces > MOST_FACES { Err(Trouble::TooLarge) } else { Ok(()) }
    }

    /// The definition for a geometry with the materials an instance binds to it.
    fn shape(&mut self, n: Xml<'a>) -> Result<Option<usize>, Trouble> {
        let id = link(n.attribute("url"));
        let mesh = match self.meshes.get(id) {
            Some(m) => m.clone(),
            None => {
                let found = self.ids.get(id).copied();
                let m = match found.and_then(|g| Some((g, child(g, "mesh")?))) {
                    Some((g, m)) => Some(Rc::new(self.mesh(g, m)?)),
                    None => {
                        self.raw.skip("geometry that is not a mesh");
                        None
                    }
                };
                self.meshes.insert(id, m.clone());
                m
            }
        };
        let Some(mesh) = mesh else { return Ok(None) };
        let bound: HashMap<&str, &'a str> = n
            .descendants()
            .filter(|c| c.tag_name().name() == "instance_material")
            .filter_map(|m| Some((m.attribute("symbol")?, link(m.attribute("target")))))
            .collect();
        let chosen: Vec<Option<u32>> = mesh.symbols.iter().map(|s| bound.get(&s[..]).and_then(|id| self.material(id))).collect();
        if let Some(&d) = self.shapes.get(&(id, chosen.clone())) {
            return Ok(Some(d));
        }
        self.count(mesh.faces.len())?;
        let faces = mesh.faces.iter().map(|f| RawFace { material: f.material.and_then(|i| chosen[i as usize]), ..f.clone() }).collect();
        let lines = mesh.lines.iter().map(|l| RawLine { points: l.clone(), curve: false }).collect();
        let d = self.add(RawDef { name: mesh.name.clone(), verts: mesh.verts.clone(), faces, lines, ..RawDef::default() })?;
        self.shapes.insert((id, chosen), d);
        Ok(Some(d))
    }

    fn mesh(&mut self, g: Xml<'a>, m: Xml<'a>) -> Result<Mesh, Trouble> {
        self.progress.at(50 + (g.range().start as f64 / self.size.max(1) as f64 * 950.0) as usize, 1000)?;
        let mut out = Mesh { name: Self::name(g), ..Mesh::default() };
        let mut sources: HashMap<&str, Rc<Source>> = HashMap::new();
        for s in children(m, "source") {
            let Some(id) = s.attribute("id") else { continue };
            let Some(array) = child(s, "float_array") else { continue };
            let accessor = child(s, "technique_common").and_then(|t| child(t, "accessor"));
            let of = |name: &str, or: usize| accessor.and_then(|a| a.attribute(name)?.parse().ok()).unwrap_or(or);
            let values = numbers(array);
            if values.len() > MOST_VERTS * 3 {
                return Err(Trouble::TooLarge);
            }
            sources.insert(id, Rc::new(Source { values, offset: of("offset", 0).min(1000), stride: of("stride", 3).clamp(1, 1000) }));
        }
        let vertices = child(m, "vertices");
        let in_vertices = |semantic: &str| {
            let mut all = vertices.iter().flat_map(|v| children(*v, "input"));
            all.find(|i| i.attribute("semantic") == Some(semantic)).and_then(|i| sources.get(link(i.attribute("source"))).cloned())
        };
        let Some(pos) = in_vertices("POSITION") else { return Ok(out) };
        let n = (pos.values.len().saturating_sub(pos.offset) / pos.stride).min(MOST_VERTS);
        out.verts = (0..n).map(|i| pos.vec3(i).unwrap_or(DVec3::NAN)).collect();

        for prim in m.children().filter(Xml::is_element) {
            let kind = prim.tag_name().name();
            if !matches!(kind, "triangles" | "polylist" | "polygons" | "trifans" | "tristrips" | "lines" | "linestrips") {
                continue;
            }
            // Where in each corner's numbers the vertex, normal and picture place are.
            let (mut vertex, mut normal, mut place, mut stride) = (None, None, None, 1);
            for i in children(prim, "input") {
                let offset = i.attribute("offset").and_then(|o| o.parse::<usize>().ok()).unwrap_or(0).min(64);
                stride = stride.max(offset + 1);
                let source = || sources.get(link(i.attribute("source"))).cloned();
                match i.attribute("semantic") {
                    Some("VERTEX") => vertex = Some(offset),
                    Some("NORMAL") => normal = source().map(|s| (offset, s)),
                    Some("TEXCOORD") if place.is_none() => place = source().map(|s| (offset, s)),
                    _ => {}
                }
            }
            let Some(at) = vertex else { continue };
            normal = normal.or_else(|| Some((at, in_vertices("NORMAL")?)));
            place = place.or_else(|| Some((at, in_vertices("TEXCOORD")?)));
            let symbol = prim.attribute("material").map(|s| {
                let known = out.symbols.iter().position(|x| x == s);
                known.unwrap_or_else(|| {
                    out.symbols.push(s.into());
                    out.symbols.len() - 1
                }) as u32
            });
            // Corners as tuples of numbers.
            let list = |p: Xml| -> Vec<u32> { words(p).map(|w| w.parse().unwrap_or(u32::MAX)).collect() };
            let mut bad = 0;
            let mut face = |loops: &[&[u32]], out: &mut Mesh| {
                let corner = |c: &[u32]| c.get(at).copied().filter(|v| (*v as usize) < n);
                let ids: Option<Vec<Vec<u32>>> = loops.iter().map(|l| l.chunks_exact(stride).map(corner).collect()).collect();
                let Some(mut ids) = ids.filter(|l| l.first().is_some_and(|l| l.len() > 2)) else {
                    bad += 1;
                    return;
                };
                let outer = || loops[0].chunks_exact(stride);
                let mut uv: Vec<DVec2> = match &place {
                    Some((o, s)) => outer().map(|c| Some(DVec2::new(s.get(c[*o] as usize, 0)?, s.get(c[*o] as usize, 1)?))).collect::<Option<_>>().unwrap_or_default(),
                    None => vec![],
                };
                // A few programs write contours against the normal; the normal tells the front.
                if let Some((o, s)) = &normal {
                    let given: DVec3 = outer().filter_map(|c| s.vec3(c[*o] as usize)).sum();
                    let pts: Vec<DVec3> = ids[0].iter().map(|&v| out.verts[v as usize]).collect();
                    let turn = crate::geom::newell(&pts);
                    if given.dot(turn) < -0.5 * given.length() * turn.length() {
                        ids.iter_mut().for_each(|l| l.reverse());
                        uv.reverse();
                    }
                }
                out.faces.push(RawFace { loops: ids, material: symbol, uv });
            };
            match kind {
                "triangles" => {
                    for p in children(prim, "p") {
                        list(p).chunks_exact(stride * 3).for_each(|t| face(&[t], &mut out));
                    }
                }
                "polylist" => {
                    let counts: Vec<usize> = child(prim, "vcount").map(|c| words(c).map(|w| w.parse().unwrap_or(0)).collect()).unwrap_or_default();
                    let all: Vec<u32> = children(prim, "p").flat_map(list).collect();
                    let mut from = 0usize;
                    for c in counts {
                        let to = from.saturating_add(c.saturating_mul(stride));
                        let Some(l) = all.get(from..to) else { break };
                        face(&[l], &mut out);
                        from = to;
                    }
                }
                "polygons" => {
                    for p in prim.children().filter(Xml::is_element) {
                        match p.tag_name().name() {
                            "p" => face(&[&list(p)], &mut out),
                            "ph" => {
                                let loops: Vec<Vec<u32>> = children(p, "p").take(1).chain(children(p, "h")).map(list).collect();
                                face(&loops.iter().map(|l| &l[..]).collect::<Vec<_>>(), &mut out);
                            }
                            _ => {}
                        }
                    }
                }
                "trifans" | "tristrips" => {
                    for p in children(prim, "p") {
                        let l = list(p);
                        let c: Vec<&[u32]> = l.chunks_exact(stride).collect();
                        for i in 2..c.len() {
                            let t = match kind {
                                "trifans" => [c[0], c[i - 1], c[i]],
                                _ if i % 2 == 0 => [c[i - 2], c[i - 1], c[i]],
                                _ => [c[i - 1], c[i - 2], c[i]],
                            };
                            face(&[&t.concat()], &mut out);
                        }
                    }
                }
                _ => {
                    for p in children(prim, "p") {
                        let l = list(p);
                        let points: Vec<u32> = l.chunks_exact(stride).map(|c| c[at]).filter(|v| (*v as usize) < n).collect();
                        if kind == "lines" {
                            out.lines.extend(points.chunks_exact(2).map(<[u32]>::to_vec));
                        } else if points.len() > 1 {
                            out.lines.push(points);
                        }
                    }
                }
            }
            for _ in 0..bad {
                self.raw.skip("damaged faces");
            }
            if out.faces.len() > MOST_FACES {
                return Err(Trouble::TooLarge);
            }
        }
        Ok(out)
    }

    fn material(&mut self, id: &'a str) -> Option<u32> {
        if let Some(known) = self.materials.get(id) {
            return *known;
        }
        let made = self.read_material(id).map(|m| {
            self.raw.materials.push(m);
            self.raw.materials.len() as u32 - 1
        });
        self.materials.insert(id, made);
        made
    }
    fn read_material(&mut self, id: &str) -> Option<RawMaterial> {
        let m = *self.ids.get(id)?;
        let e = *self.ids.get(link(child(m, "instance_effect")?.attribute("url")))?;
        let common = child(e, "profile_COMMON")?;
        let look = child(common, "technique")?.children().find(Xml::is_element)?;
        let mut out = RawMaterial { name: Self::name(m), color: [200; 3], alpha: 1.0, picture: None };
        let rgba = |n: Xml| child(n, "color").map(numbers).filter(|c| c.len() >= 3);
        if let Some(d) = child(look, "diffuse") {
            if let Some(c) = rgba(d) {
                out.color = std::array::from_fn(|i| (c[i].clamp(0.0, 1.0) * 255.0).round() as u8);
            } else if let Some(t) = child(d, "texture").and_then(|t| t.attribute("texture")) {
                // Sampler → surface → image, or directly the image.
                let param = |sid: &str| common.descendants().find(|n| n.tag_name().name() == "newparam" && n.attribute("sid") == Some(sid));
                let text = |n: Option<Xml<'a>>, name: &str| n.and_then(|n| n.descendants().find(|c| c.tag_name().name() == name)?.text()).map(str::trim);
                let surface = text(param(t), "source").unwrap_or(t);
                let image = text(param(surface), "init_from").unwrap_or(surface);
                let file = self.ids.get(image).and_then(|i| {
                    let from = child(*i, "init_from")?;
                    from.text().filter(|t| !t.trim().is_empty()).or_else(|| child(from, "ref")?.text())
                });
                let file = file.map(|f| unescape(f.trim()));
                match file.and_then(|f| Some((self.beside.read(&f)?, f))) {
                    Some((b, f)) => out.picture = Some((f, b)),
                    None => self.raw.skip("missing pictures"),
                }
            }
        }
        let factor = child(look, "transparency").and_then(|t| child(t, "float")).and_then(|f| numbers(f).first().copied());
        let alpha = match child(look, "transparent") {
            Some(t) => {
                let c = rgba(t).unwrap_or_else(|| vec![1.0; 4]);
                if t.attribute("opaque") == Some("RGB_ZERO") {
                    1.0 - (c[0] + c[1] + c[2]) / 3.0 * factor.unwrap_or(1.0)
                } else {
                    c.get(3).copied().unwrap_or(1.0) * factor.unwrap_or(1.0)
                }
            }
            None => factor.unwrap_or(1.0),
        };
        // Programs disagree on what 0 means, but hardly anybody writes materials that cannot be seen.
        out.alpha = if alpha > 0.0 { alpha.min(1.0) } else { 1.0 };
        Some(out)
    }
}
