// SPDX-License-Identifier: MIT
//! Local, read-only STEP display tessellator. No external resolver or CAD runtime.
//! This is a bounded subset of ISO 10303-21, not a solid-modeling kernel.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
type P = [f64; 3];
type R<T> = Result<T, String>;

#[path = "step_surfaces.rs"]
mod surfaces;
use surfaces::{Frame, Surface};
#[path = "step_edges.rs"]
mod edges;
#[path = "step_splines.rs"]
mod splines;

#[derive(Clone, Debug)]
pub struct StepTriangle {
    pub vertices: [[f64; 3]; 3],
    pub color: Option<[f32; 3]>,
}
#[derive(Clone, Debug)]
pub struct StepMesh {
    pub triangles: Vec<StepTriangle>,
}
pub const MAX_STEP_BYTES: usize = 32 * 1024 * 1024;
const MAX_TRIS: usize = 300_000;

#[derive(Debug)]
enum Val {
    Id(u32),
    Num(f64),
    Atom(String),
    List(Vec<Val>),
    Typed(Ent),
    Str,
}
impl Val {
    fn id(&self) -> R<u32> {
        if let Self::Id(v) = self {
            Ok(*v)
        } else {
            Err("expected entity reference".into())
        }
    }
    fn list(&self) -> R<&[Val]> {
        if let Self::List(v) = self {
            Ok(v)
        } else {
            Err("expected STEP list".into())
        }
    }
    fn num(&self) -> R<f64> {
        if let Self::Num(v) = self {
            Ok(*v)
        } else {
            Err("expected STEP number".into())
        }
    }
    fn atom(&self) -> R<&str> {
        if let Self::Atom(v) = self {
            Ok(v)
        } else {
            Err("expected STEP enumeration".into())
        }
    }
    fn flag(&self) -> R<bool> {
        match self.atom()? {
            ".T." => Ok(true),
            ".F." => Ok(false),
            _ => Err("expected logical .T./.F.".into()),
        }
    }
}
#[derive(Debug)]
struct Ent {
    kind: String,
    args: Vec<Val>,
    components: Vec<Ent>,
}
impl Ent {
    fn arg(&self, i: usize) -> R<&Val> {
        self.args
            .get(i)
            .ok_or_else(|| format!("missing argument {} in {}", i + 1, self.kind))
    }
    fn at(&self, i: usize) -> R<u32> {
        self.arg(i)?.id()
    }
    fn component(&self, k: &str) -> Option<&Self> {
        if self.kind == k {
            Some(self)
        } else {
            self.components.iter().find(|e| e.kind == k)
        }
    }
}
struct Reader<'a> {
    b: &'a [u8],
    i: usize,
    tokens: usize,
}
impl Reader<'_> {
    fn err(&self, s: &str) -> String {
        format!("{s} at STEP byte {}", self.i)
    }
    fn peek(&mut self) -> R<u8> {
        loop {
            while self.b.get(self.i).is_some_and(u8::is_ascii_whitespace) {
                self.i += 1
            }
            if self.b.get(self.i..self.i + 2) == Some(b"/*") {
                let n = self.b[self.i + 2..]
                    .windows(2)
                    .position(|p| p == b"*/")
                    .ok_or_else(|| self.err("unterminated comment"))?;
                self.i += n + 4;
                continue;
            }
            return self
                .b
                .get(self.i)
                .copied()
                .ok_or_else(|| self.err("unexpected end"));
        }
    }
    fn take(&mut self, c: u8) -> R<()> {
        if self.peek()? != c {
            return Err(self.err("unexpected STEP token"));
        }
        self.i += 1;
        Ok(())
    }
    fn word(&mut self) -> R<String> {
        self.peek()?;
        let s = self.i;
        while self
            .b
            .get(self.i)
            .is_some_and(|x| x.is_ascii_alphanumeric() || *x == b'_')
        {
            self.i += 1
        }
        if s == self.i || self.i - s > 160 {
            return Err(self.err("invalid entity name"));
        }
        Ok(self.b[s..self.i]
            .iter()
            .map(|x| x.to_ascii_uppercase() as char)
            .collect())
    }
    fn id(&mut self) -> R<u32> {
        self.take(b'#')?;
        let s = self.i;
        while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1
        }
        std::str::from_utf8(&self.b[s..self.i])
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| self.err("invalid STEP ID"))
    }
    fn string(&mut self, q: u8) -> R<()> {
        self.take(q)?;
        loop {
            let n = self.b[self.i..]
                .iter()
                .position(|c| *c == q)
                .ok_or_else(|| self.err("unterminated STEP string"))?;
            self.i += n + 1;
            if q != b'\'' || self.b.get(self.i) != Some(&q) {
                return Ok(());
            }
            self.i += 1
        }
    }
    fn args(&mut self, d: usize) -> R<Vec<Val>> {
        if d > 40 {
            return Err(self.err("STEP nesting limit"));
        }
        self.take(b'(')?;
        let mut v = vec![];
        if self.peek()? != b')' {
            loop {
                v.push(self.value(d + 1)?);
                if self.peek()? == b')' {
                    break;
                }
                self.take(b',')?
            }
        }
        self.take(b')')?;
        Ok(v)
    }
    fn simple(&mut self, d: usize) -> R<Ent> {
        let kind = self.word()?;
        let args = self.args(d)?;
        Ok(Ent {
            kind,
            args,
            components: vec![],
        })
    }
    fn value(&mut self, d: usize) -> R<Val> {
        self.tokens += 1;
        if self.tokens > 2_800_000 {
            return Err(self.err("STEP token limit"));
        }
        let c = self.peek()?;
        match c {
            b'(' => Ok(Val::List(self.args(d)?)),
            b'#' => Ok(Val::Id(self.id()?)),
            b'\'' | b'"' => {
                self.string(c)?;
                Ok(Val::Str)
            }
            b'$' | b'*' => {
                self.i += 1;
                Ok(Val::Atom((c as char).to_string()))
            }
            b'.' if self.b.get(self.i + 1).is_some_and(u8::is_ascii_alphabetic) => {
                self.i += 1;
                let w = self.word()?;
                self.take(b'.')?;
                Ok(Val::Atom(format!(".{w}.")))
            }
            x if x.is_ascii_alphabetic() => Ok(Val::Typed(self.simple(d)?)),
            _ => {
                let s = self.i;
                while self
                    .b
                    .get(self.i)
                    .is_some_and(|c| c.is_ascii_digit() || b".-+eE".contains(c))
                {
                    self.i += 1
                }
                if self.i == s || self.i - s > 96 {
                    return Err(self.err("invalid STEP scalar"));
                }
                let v = std::str::from_utf8(&self.b[s..self.i])
                    .unwrap_or("")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| self.err("invalid or non-finite STEP scalar"))?;
                Ok(Val::Num(v))
            }
        }
    }
    fn database(mut self) -> R<Db> {
        // Skip the header as lexical records, never treating "DATA;" inside a name/comment as a section.
        loop {
            let c = self.peek()?;
            match c {
                b'\'' | b'"' => self.string(c)?,
                c if c.is_ascii_alphabetic() => {
                    let w = self.word()?;
                    if w == "DATA" && self.peek()? == b';' {
                        self.i += 1;
                        break;
                    }
                }
                _ => self.i += 1,
            }
        }
        let mut rows = BTreeMap::new();
        while self.peek()? == b'#' {
            if rows.len() >= 400_000 {
                return Err(self.err("STEP entity limit"));
            }
            let id = self.id()?;
            self.take(b'=')?;
            let e = if self.peek()? == b'(' {
                self.i += 1;
                let mut components = vec![];
                while self.peek()? != b')' {
                    if components.len() >= 64 {
                        return Err(self.err("too many complex components"));
                    }
                    components.push(self.simple(0)?);
                }
                self.i += 1;
                Ent {
                    kind: String::new(),
                    args: vec![],
                    components,
                }
            } else {
                self.simple(0)?
            };
            self.take(b';')?;
            if rows.insert(id, e).is_some() {
                return Err(self.err("duplicate entity ID"));
            }
        }
        if self.word()? != "ENDSEC" {
            return Err(self.err("invalid DATA section terminator"));
        }
        self.take(b';')?;
        // Multi-section/external STEP is not supported; do not silently drop later geometry.
        if !self.b[self.i..]
            .iter()
            .copied()
            .skip_while(u8::is_ascii_whitespace)
            .take(17)
            .eq(b"END-ISO-10303-21;".iter().copied())
        {
            return Err("unsupported extra section or missing footer".into());
        }
        Ok(Db { rows })
    }
}
struct Db {
    rows: BTreeMap<u32, Ent>,
}
fn dot(a: P, b: P) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: P) -> R<P> {
    let n = dot(a, a).sqrt();
    if !n.is_finite() || n < 1e-13 {
        return Err("invalid STEP direction".into());
    }
    Ok(a.map(|x| x / n))
}
fn sub(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] - b[i])
}
impl Db {
    fn get(&self, id: u32) -> R<&Ent> {
        self.rows
            .get(&id)
            .ok_or_else(|| format!("missing STEP entity #{id}"))
    }
    fn point(&self, id: u32) -> R<P> {
        let e = self.get(id)?;
        if !matches!(e.kind.as_str(), "CARTESIAN_POINT" | "DIRECTION") {
            return Err(format!("invalid STEP point/direction #{id}"));
        }
        let a = e.arg(1)?.list()?;
        if a.len() != 3 {
            return Err("3D coordinate expected".into());
        }
        Ok([a[0].num()?, a[1].num()?, a[2].num()?])
    }
    fn frame(&self, id: u32) -> R<Frame> {
        let e = self.get(id)?;
        if e.kind != "AXIS2_PLACEMENT_3D" {
            return Err(format!("unsupported frame {}", e.kind));
        }
        let dir = |i, def| match e.arg(i)? {
            Val::Id(id) => unit(self.point(*id)?),
            Val::Atom(k) if k == "$" => Ok(def),
            _ => Err("invalid axis".into()),
        };
        let z = dir(2, [0., 0., 1.])?;
        let hint = dir(
            3,
            if z[0].abs() < 0.999 {
                [1., 0., 0.]
            } else {
                [0., 1., 0.]
            },
        )?;
        let y = unit(cross(z, hint))?;
        Ok(Frame {
            origin: self.point(e.at(1)?)?,
            x: cross(y, z),
            y,
            z,
        })
    }
    fn length(&self, id: u32, depth: usize) -> R<f64> {
        if depth > 4 {
            return Err("invalid nested length unit".into());
        }
        let e = self.get(id)?;
        if let Some(si) = e.component("SI_UNIT") {
            if si.arg(1)?.atom()? != ".METRE." {
                return Err("unknown STEP length unit".into());
            }
            return Ok(match si.arg(0)?.atom()? {
                "$" => 1000.,
                ".MILLI." => 1.,
                ".CENTI." => 10.,
                ".MICRO." => 0.001,
                ".NANO." => 0.000001,
                ".DECI." => 100.,
                ".KILO." => 1_000_000.,
                _ => return Err("unsupported STEP metric prefix".into()),
            });
        }
        if let Some(c) = e.component("CONVERSION_BASED_UNIT") {
            let m = self.get(c.at(1)?)?;
            let m = m
                .component("MEASURE_WITH_UNIT")
                .or_else(|| m.component("LENGTH_MEASURE_WITH_UNIT"))
                .ok_or("unknown STEP unit conversion")?;
            let factor = match m.arg(0)? {
                Val::Typed(x)
                    if matches!(
                        x.kind.as_str(),
                        "LENGTH_MEASURE" | "POSITIVE_LENGTH_MEASURE"
                    ) =>
                {
                    x.arg(0)?.num()?
                }
                v => v.num()?,
            };
            let f = factor * self.length(m.at(1)?, depth + 1)?;
            if f.is_finite() && f > 0. {
                return Ok(f);
            }
        }
        Err("unsupported STEP length unit".into())
    }
    fn mm(&self, rep: u32) -> R<f64> {
        let ctx = self.get(self.get(rep)?.at(2)?)?;
        let units = ctx
            .component("GLOBAL_UNIT_ASSIGNED_CONTEXT")
            .ok_or("missing STEP representation units")?;
        for id in units.arg(0)?.list()? {
            let i = id.id()?;
            if self.get(i)?.component("LENGTH_UNIT").is_some() {
                return self.length(i, 0);
            }
        }
        Err("missing STEP length unit".into())
    }
    fn surface(&self, id: u32) -> R<Surface> {
        let e = self.get(id)?;
        let a = || self.frame(e.at(1)?);
        let n = |i| e.arg(i)?.num();
        match e.kind.as_str() {
            "PLANE" => Ok(Surface::Plane),
            "CYLINDRICAL_SURFACE" => Ok(Surface::Cylinder(a()?, n(2)?)),
            "CONICAL_SURFACE" => Ok(Surface::Cone(a()?, n(2)?, n(3)?)),
            "TOROIDAL_SURFACE" => Ok(Surface::Torus(a()?, n(2)?, n(3)?)),
            "SPHERICAL_SURFACE" => Ok(Surface::Sphere(a()?, n(2)?)),
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let v = self.get(e.at(2)?)?;
                if v.kind != "VECTOR" {
                    return Err("invalid extrusion vector".into());
                }
                Ok(Surface::Extrusion(unit(self.point(v.at(1)?)?)?))
            }
            k => Err(format!("unsupported STEP surface: {k}")),
        }
    }
    fn refs(&self, id: u32, i: usize) -> R<Vec<u32>> {
        self.get(id)?.arg(i)?.list()?.iter().map(Val::id).collect()
    }
    fn colors(&self) -> R<HashMap<u32, [f32; 3]>> {
        fn scan(d: &Db, id: u32, l: usize, b: &mut usize) -> Option<[f32; 3]> {
            if l > 12 || *b == 0 {
                return None;
            }
            *b -= 1;
            let e = d.get(id).ok()?;
            if e.kind == "COLOUR_RGB" {
                let read = |i| {
                    let f = e.arg(i).ok()?.num().ok()?;
                    (0.0..=1.0).contains(&f).then_some(f as f32)
                };
                return Some([read(1)?, read(2)?, read(3)?]);
            }
            if !matches!(
                e.kind.as_str(),
                "PRESENTATION_STYLE_ASSIGNMENT"
                    | "SURFACE_STYLE_USAGE"
                    | "SURFACE_SIDE_STYLE"
                    | "SURFACE_STYLE_FILL_AREA"
                    | "FILL_AREA_STYLE"
                    | "FILL_AREA_STYLE_COLOUR"
                    | "SURFACE_STYLE_RENDERING"
                    | "SURFACE_STYLE_RENDERING_WITH_PROPERTIES"
            ) {
                return None;
            }
            e.args
                .iter()
                .flat_map(|v| match v {
                    Val::List(xs) => xs.as_slice(),
                    _ => std::slice::from_ref(v),
                })
                .filter_map(|v| v.id().ok())
                .find_map(|i| scan(d, i, l + 1, b))
        }
        let mut out = HashMap::new();
        for e in self
            .rows
            .values()
            .filter(|e| matches!(e.kind.as_str(), "STYLED_ITEM" | "OVER_RIDING_STYLED_ITEM"))
        {
            let target = e.at(2)?;
            let mut budget = 64;
            for s in e.arg(1)?.list()? {
                if let Some(rgb) = scan(self, s.id()?, 0, &mut budget) {
                    out.insert(target, rgb);
                    break;
                }
            }
        }
        Ok(out)
    }
}

#[derive(Copy, Clone)]
struct Aff {
    origin: P,
    axes: [P; 3],
}
impl Aff {
    const ID: Self = Self {
        origin: [0.; 3],
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
    };
    fn dir(self, v: P) -> P {
        std::array::from_fn(|i| (0..3).map(|k| self.axes[k][i] * v[k]).sum())
    }
    fn point(self, p: P) -> P {
        let v = self.dir(p);
        std::array::from_fn(|i| self.origin[i] + v[i])
    }
    fn then(self, child: Self) -> Self {
        Self {
            origin: self.point(child.origin),
            axes: child.axes.map(|v| self.dir(v)),
        }
    }
    fn inv(self) -> Self {
        let axes = std::array::from_fn(|i| std::array::from_fn(|j| self.axes[j][i]));
        Self {
            origin: self.axes.map(|v| -dot(v, self.origin)),
            axes,
        }
    }
    fn from(f: Frame, mm: f64) -> Self {
        Self {
            origin: f.origin.map(|x| x * mm),
            axes: [f.x, f.y, f.z],
        }
    }
}
fn representation(e: &Ent) -> bool {
    e.kind == "SHAPE_REPRESENTATION"
        || e.kind.ends_with("_SHAPE_REPRESENTATION")
            && e.kind != "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION"
}
type Links = BTreeMap<u32, Vec<(u32, Aff)>>;
struct Render<'a> {
    db: &'a Db,
    colors: HashMap<u32, [f32; 3]>,
    tris: Vec<StepTriangle>,
    links: Links,
    budget: usize,
}
impl Render<'_> {
    fn walk(&mut self, id: u32, world: Aff, stack: &mut HashSet<u32>) -> R<()> {
        if self.budget == 0 {
            return Err("STEP assembly instance limit".into());
        }
        self.budget -= 1;
        if !stack.insert(id) || stack.len() > 64 {
            return Err("cyclic/deep STEP assembly".into());
        }
        let d = self.db;
        let mm = d.mm(id)?;
        for item in d.refs(id, 1)? {
            self.item(item, mm, world, None, 0)?
        }
        for (child, tf) in self.links.get(&id).cloned().unwrap_or_default() {
            self.walk(child, world.then(tf), stack)?
        }
        stack.remove(&id);
        Ok(())
    }
    fn item(&mut self, id: u32, mm: f64, t: Aff, inherit: Option<[f32; 3]>, depth: u32) -> R<()> {
        if self.budget == 0 || depth > 16 {
            return Err("STEP display geometry limit".into());
        }
        self.budget -= 1;
        let d = self.db;
        let e = d.get(id)?;
        let color = self.colors.get(&id).copied().or(inherit);
        match e.kind.as_str() {
            "AXIS2_PLACEMENT_3D" => Ok(()),
            "MANIFOLD_SOLID_BREP" | "FACETED_BREP" => self.item(e.at(1)?, mm, t, color, depth + 1),
            "BREP_WITH_VOIDS" => {
                self.item(e.at(1)?, mm, t, color, depth + 1)?;
                for s in d.refs(id, 2)? {
                    self.item(s, mm, t, color, depth + 1)?
                }
                Ok(())
            }
            "ORIENTED_CLOSED_SHELL" => self.item(e.at(2)?, mm, t, color, depth + 1),
            "SHELL_BASED_SURFACE_MODEL"
            | "FACE_BASED_SURFACE_MODEL"
            | "CLOSED_SHELL"
            | "OPEN_SHELL"
            | "CONNECTED_FACE_SET" => {
                for s in d.refs(id, 1)? {
                    self.item(s, mm, t, color, depth + 1)?
                }
                Ok(())
            }
            "ADVANCED_FACE" | "FACE_SURFACE" | "FACE" => {
                let mut rings = Vec::new();
                let mut vertices = 0;
                for bound_id in d.refs(id, 1)? {
                    let b = d.get(bound_id)?;
                    if !matches!(b.kind.as_str(), "FACE_BOUND" | "FACE_OUTER_BOUND") {
                        return Err(format!("unsupported face boundary {}", b.kind));
                    }
                    let mut ring = d.ring(b.at(1)?)?;
                    if !b.arg(2)?.flag()? {
                        ring.reverse()
                    }
                    vertices += ring.len();
                    if vertices > 16_384 {
                        return Err("STEP face exceeds display boundary limit".into());
                    }
                    if b.kind == "FACE_OUTER_BOUND" {
                        rings.insert(0, ring)
                    } else {
                        rings.push(ring)
                    }
                }
                if rings.is_empty() {
                    return Err("STEP face without boundary".into());
                }
                let same_sense = e.kind == "FACE" || e.arg(3)?.flag()?;
                let patch = if e.kind == "FACE" {
                    None
                } else {
                    splines::Patch::read(d, d.get(e.at(2)?)?)?
                };
                let tris = if let Some(patch) = patch {
                    surfaces::tessellate_patch(&patch, &rings, same_sense)
                } else {
                    let surface = if e.kind == "FACE" {
                        Surface::Plane
                    } else {
                        d.surface(e.at(2)?)?
                    };
                    surfaces::tessellate_oriented(&surface, &rings, same_sense)
                }
                .map_err(|s| format!("face #{id}: {s}"))?;
                for vertices in tris {
                    self.triangle(vertices, mm, t, color)?
                }
                Ok(())
            }
            k => Err(format!("unsupported STEP geometry: {k} (#{id})")),
        }
    }
    fn triangle(&mut self, points: [P; 3], mm: f64, t: Aff, color: Option<[f32; 3]>) -> R<()> {
        if self.tris.len() >= MAX_TRIS {
            return Err("STEP triangle limit exceeded".into());
        }
        let vertices = points.map(|p| t.point(p.map(|v| v * mm)));
        if vertices
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e8)
        {
            return Err("invalid STEP vertex".into());
        }
        let n = cross(sub(vertices[1], vertices[0]), sub(vertices[2], vertices[0]));
        if dot(n, n) > 1e-24 {
            self.tris.push(StepTriangle { vertices, color })
        }
        Ok(())
    }
}
/// Parse a self-contained Part 21 solid model. Units are converted to mm; all instance
/// placements are applied. Failure never returns an incomplete assembly for display.
pub fn parse_step(data: &[u8]) -> R<StepMesh> {
    if data.len() > MAX_STEP_BYTES {
        return Err("STEP file exceeds 32 MiB".into());
    }
    let data = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
    if !data
        .iter()
        .copied()
        .skip_while(u8::is_ascii_whitespace)
        .take(13)
        .eq(b"ISO-10303-21;".iter().copied())
    {
        return Err("not an ISO-10303-21 STEP file".into());
    }
    let d = Reader {
        b: data,
        i: 0,
        tokens: 0,
    }
    .database()?;
    let mut roots: BTreeSet<_> = d
        .rows
        .iter()
        .filter(|(_, e)| representation(e))
        .map(|(i, _)| *i)
        .collect();
    let mut links = Links::new();
    for e in d.rows.values() {
        if let Some(x) = e.component("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION") {
            let r = e
                .component("REPRESENTATION_RELATIONSHIP")
                .ok_or("malformed assembly link")?;
            let child = r.at(2)?;
            let parent = r.at(3)?;
            let def = d.get(x.at(0)?)?;
            if def.kind != "ITEM_DEFINED_TRANSFORMATION" {
                return Err(format!("unsupported STEP placement {}", def.kind));
            }
            let a = Aff::from(d.frame(def.at(2)?)?, d.mm(child)?);
            let b = Aff::from(d.frame(def.at(3)?)?, d.mm(parent)?);
            links
                .entry(parent)
                .or_default()
                .push((child, b.then(a.inv())));
            roots.remove(&child);
        } else if e.kind == "SHAPE_REPRESENTATION_RELATIONSHIP" {
            let from = e.at(2)?;
            let to = e.at(3)?;
            if from == to {
                return Err("cyclic shape relationship".into());
            }
            links.entry(from).or_default().push((to, Aff::ID));
            roots.remove(&to);
        }
    }
    if roots.is_empty() {
        return Err("STEP file has no supported root shape representation".into());
    }
    let mut render = Render {
        db: &d,
        colors: d.colors()?,
        tris: vec![],
        links,
        budget: 500_000,
    };
    for id in roots {
        render.walk(id, Aff::ID, &mut HashSet::new())?
    }
    if render.tris.is_empty() {
        return Err("STEP contains no displayable faces".into());
    }
    Ok(StepMesh {
        triangles: render.tris,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn envelope(body: &str) -> String {
        format!(
            "ISO-10303-21;HEADER;FILE_DESCRIPTION(('DATA;'),'2;1');ENDSEC;DATA;{body}ENDSEC;END-ISO-10303-21;"
        )
    }
    const FLAT:&str="
    #1=SHAPE_REPRESENTATION('',(#2),#30);#2=FACETED_BREP('',#3);
    #3=CLOSED_SHELL('',(#4));#4=FACE('',(#5));#5=FACE_OUTER_BOUND('',#6,.T.);
    #6=POLY_LOOP('',(#7,#8,#9));#7=CARTESIAN_POINT('',(0.,0.,0.));
    #8=CARTESIAN_POINT('',(2.,0.,0.));#9=CARTESIAN_POINT('',(0.,1.,0.));
    #30=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#31)) REPRESENTATION_CONTEXT('',''));
    #31=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.CENTI.,.METRE.));";
    #[test]
    fn faceted_centimetres_and_colour() {
        let text = envelope(
            &(FLAT.to_owned()
                + "
    #41=STYLED_ITEM('a;''b',(#42),#2);#42=PRESENTATION_STYLE_ASSIGNMENT((#43));
    #43=SURFACE_STYLE_USAGE(.BOTH.,#44);#44=SURFACE_SIDE_STYLE('',(#45));
    #45=SURFACE_STYLE_FILL_AREA(#46);#46=FILL_AREA_STYLE('',(#47));
    #47=FILL_AREA_STYLE_COLOUR('',#48);#48=COLOUR_RGB('',0.1,0.4,0.8);"),
        );
        let m = parse_step(text.as_bytes()).unwrap();
        assert_eq!(m.triangles.len(), 1);
        let t = &m.triangles[0];
        assert_eq!(t.color, Some([0.1, 0.4, 0.8]));
        assert!(t.vertices.contains(&[20., 0., 0.]));
        assert!(t.vertices.contains(&[0., 10., 0.]));
    }
    #[test]
    fn unknown_face_does_not_return_partial_mesh() {
        let text = envelope(
            &FLAT
                .replace("#4));", "#4,#99));")
                .replace("#4=FACE", "#99=CURVED_UNKNOWN('',());#4=FACE"),
        );
        assert!(
            parse_step(text.as_bytes())
                .unwrap_err()
                .contains("CURVED_UNKNOWN")
        );
    }
    #[test]
    fn rotated_translated_assembly_in_cm() {
        let text=envelope(&(FLAT.to_owned()+"
    #50=SHAPE_REPRESENTATION('',(#51),#30);#51=AXIS2_PLACEMENT_3D('',#7,$,$);
    #52=AXIS2_PLACEMENT_3D('',#8,$,#53);#53=DIRECTION('',(0.,1.,0.));
    #54=ITEM_DEFINED_TRANSFORMATION('','',#51,#52);
    #55=(REPRESENTATION_RELATIONSHIP('','',#1,#50) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#54) SHAPE_REPRESENTATION_RELATIONSHIP());"));
        let m = parse_step(text.as_bytes()).unwrap();
        assert_eq!(m.triangles.len(), 1);
        let v = m.triangles[0].vertices;
        for p in [[20., 0., 0.], [20., 20., 0.], [10., 0., 0.]] {
            assert!(v.contains(&p), "{v:?}")
        }
    }
    #[test]
    fn nodalab_export_roundtrip_in_mm() {
        let bytes = br#"{"size":[12.5,7],"thickness":1.6,"holes":[],"parts":[]}"#;
        let written = crate::pcb_step::export(bytes).unwrap();
        let m = parse_step(written.as_bytes()).unwrap();
        assert_eq!(m.triangles.len(), 12);
        for (i, expected) in [(0, 12.5), (1, 7.), (2, 0.8)] {
            let max = m
                .triangles
                .iter()
                .flat_map(|t| t.vertices)
                .map(|p| p[i])
                .fold(f64::NEG_INFINITY, f64::max);
            assert!((max - expected).abs() < 1e-8)
        }
    }
    #[test]
    fn complex_units_inches() {
        let body = FLAT.replace(
            "SI_UNIT(.CENTI.,.METRE.)",
            "CONVERSION_BASED_UNIT('INCH',#32)",
        );
        let txt = envelope(
            &(body
                + "#32=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#33);#33=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));"),
        );
        assert!(
            parse_step(txt.as_bytes()).unwrap().triangles[0]
                .vertices
                .contains(&[50.8, 0., 0.])
        );
    }
    #[test]
    fn corrupt_and_unknown_units_reject() {
        for t in [
            envelope(&FLAT.replace("#6,.T.", "#666,.T.")),
            envelope(&FLAT.replace("METRE", "SECOND")),
            envelope(&FLAT.replace("1.,0.", "1.E999,0.")),
            envelope(&FLAT.replace("#7=CARTESIAN", "#8=CARTESIAN")),
        ] {
            assert!(parse_step(t.as_bytes()).is_err())
        }
    }
    fn curved_face(surface: &str, inner: bool) -> String {
        let mut data = FLAT
            .replace("FACE('',(#5))", "ADVANCED_FACE('',(#5),#40,.T.)")
            .replace("(#7,#8,#9)", "(#7,#8,#10,#9)");
        if inner {
            data = data.replace("(#5),#40", "(#5,#20),#40");
        }
        // The inner contour lies exactly on the quadratic arch z=2u(1-u).
        envelope(&format!(
            "{data}
            #10=CARTESIAN_POINT('',(2.,1.,0.));
            #11=CARTESIAN_POINT('',(1.,0.,1.));
            #12=CARTESIAN_POINT('',(1.,1.,1.));
            #20=FACE_BOUND('',#21,.T.);
            #21=POLY_LOOP('',(#22,#23,#24,#25));
            #22=CARTESIAN_POINT('',(0.5,0.25,0.375));
            #23=CARTESIAN_POINT('',(0.5,0.75,0.375));
            #24=CARTESIAN_POINT('',(1.5,0.75,0.375));
            #25=CARTESIAN_POINT('',(1.5,0.25,0.375));
            #40={surface};"
        ))
    }

    #[test]
    fn trimmed_patch_preserves_aperture_units_and_curvature() {
        for surface in [
            "BEZIER_SURFACE('',2,1,((#7,#9),(#11,#12),(#8,#10)),.UNSPECIFIED.,.F.,.F.,.F.)",
            "B_SPLINE_SURFACE_WITH_KNOTS('',2,1,((#7,#9),(#11,#12),(#8,#10)),.UNSPECIFIED.,.F.,.F.,.F.,(3,3),(2,2),(-1.,2.),(0.,1.),.UNSPECIFIED.)",
        ] {
            let data = curved_face(surface, true);
            let mesh = parse_step(data.as_bytes()).unwrap();
            let mut area = 0.;
            let mut peak = 0.0_f64;
            for tri in mesh.triangles {
                let [a, b, c] = tri.vertices;
                let norm = cross(sub(b, a), sub(c, a));
                assert!(norm[2] > 0.);
                area += norm[2] * 0.5;
                for [x, y, z] in tri.vertices {
                    assert!((z - x * (1. - x / 20.)).abs() < 1e-7);
                    assert!(!(x > 5.000001 && x < 14.999999 && y > 2.500001 && y < 7.499999));
                    peak = peak.max(z);
                }
            }
            assert!((peak - 5.).abs() < 1e-7 && (area - 150.).abs() < 1e-6);
            assert!(parse_step(data.replace("0.375", "0.45").as_bytes()).is_err());
        }
    }
    #[test]
    fn rational_surface_obeys_weights_orientation_and_rejects_bad_lattices() {
        let data=curved_face("(BOUNDED_SURFACE() B_SPLINE_SURFACE(2,1,((#7,#9),(#11,#12),(#8,#10)),.UNSPECIFIED.,.F.,.F.,.F.)
            B_SPLINE_SURFACE_WITH_KNOTS((3,3),(2,2),(0.,1.),(0.,1.),.UNSPECIFIED.)
            GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(((1.,1.),(3.,3.),(1.,1.))) REPRESENTATION_ITEM('') SURFACE())",false)
            .replace("#40,.T.","#40,.F.");
        let mesh = parse_step(data.as_bytes()).unwrap();
        assert!(
            mesh.triangles
                .iter()
                .flat_map(|t| t.vertices)
                .any(|[x, _, z]| (x - 10.).abs() < 1e-9 && (z - 7.5).abs() < 1e-9)
        );
        for tri in mesh.triangles {
            let [a, b, c] = tri.vertices;
            assert!(cross(sub(b, a), sub(c, a))[2] < 0.);
        }
        for (a, b) in [
            ("3.,3.", "0.,0."),
            ("3.,3.", "1."),
            ("#11,#12", "#11"),
            ("3,3", "3,2"),
            ("2,1,(", "11,1,("),
        ] {
            assert!(parse_step(data.replace(a, b).as_bytes()).is_err(), "{a}");
        }
    }
}
