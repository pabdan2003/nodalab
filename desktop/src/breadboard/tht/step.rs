// SPDX-License-Identifier: MIT
//! Small AP214 faceted BREP writer. All positions are millimetres, Z up.
//! Each primitive is a closed shell sharing vertices along its edges.
use std::collections::BTreeMap;
use std::fmt::Write;
type P = [f64; 3];
#[derive(Default)]
pub(super) struct Part {
    data: String,
    id: usize,
    bodies: Vec<String>,
    styles: BTreeMap<u32, String>,
    painted: Vec<String>,
}
fn vector(a: P, b: P) -> P {
    std::array::from_fn(|i| b[i] - a[i])
}
fn unit(p: P) -> P {
    let len = p.iter().map(|x| x * x).sum::<f64>().sqrt();
    p.map(|x| x / len)
}
fn cross([x, y, z]: P, [a, b, c]: P) -> P {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
impl Part {
    fn add(&mut self, s: String) -> String {
        self.id += 1;
        let id = format!("#{}", self.id);
        writeln!(self.data, "{id}={s};").unwrap();
        id
    }
    fn style(&mut self, c: u32) -> String {
        if let Some(id) = self.styles.get(&c) {
            return id.clone();
        }
        let [r, g, b] = [16, 8, 0].map(|i| ((c >> i) & 255u32) as f64 / 255.);
        let mut a = self.add(format!("COLOUR_RGB('',{r:.6},{g:.6},{b:.6})"));
        for (l, r) in [
            ("FILL_AREA_STYLE_COLOUR('',", ")"),
            ("FILL_AREA_STYLE('',(", "))"),
            ("SURFACE_STYLE_FILL_AREA(", ")"),
            ("SURFACE_SIDE_STYLE('',(", "))"),
            ("SURFACE_STYLE_USAGE(.BOTH.,", ")"),
            ("PRESENTATION_STYLE_ASSIGNMENT((", "))"),
        ] {
            a = self.add(format!("{l}{a}{r}"));
        }
        self.styles.insert(c, a.clone());
        a
    }
    fn dir(&mut self, p: P) -> String {
        let [x, y, z] = unit(p);
        self.add(format!("DIRECTION('',({x:.9},{y:.9},{z:.9}))"))
    }
    fn shell(&mut self, points: Vec<P>, color: u32) {
        let n = points.len() / 2;
        let refs: Vec<_> = points
            .iter()
            .map(|[x, y, z]| self.add(format!("CARTESIAN_POINT('',({x:.6},{y:.6},{z:.6}))")))
            .collect();
        let mut faces = vec![];
        let mut face = |indices: Vec<usize>| {
            let [a, b, c] = [0, 1, 2].map(|i| points[indices[i]]);
            let axis = self.dir(cross(vector(a, b), vector(a, c)));
            let tangent = self.dir(vector(a, b));
            let pos = self.add(format!(
                "AXIS2_PLACEMENT_3D('',{},{axis},{tangent})",
                refs[indices[0]]
            ));
            let plane = self.add(format!("PLANE('',{pos})"));
            let ring = indices
                .iter()
                .map(|&i| refs[i].as_str())
                .collect::<Vec<_>>()
                .join(",");
            let poly = self.add(format!("POLY_LOOP('',({ring}))"));
            let bound = self.add(format!("FACE_OUTER_BOUND('',{poly},.T.)"));
            faces.push(self.add(format!("FACE_SURFACE('',({bound}),{plane},.T.)")));
        };
        face((0..n).rev().collect());
        face((n..2 * n).collect());
        for i in 0..n {
            let j = (i + 1) % n;
            face(vec![i, j, n + j, n + i]);
        }
        let shell = self.add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
        let body = self.add(format!("FACETED_BREP('',{shell})"));
        let style = self.style(color);
        let item = self.add(format!("STYLED_ITEM('',({style}),{body})"));
        self.bodies.push(body);
        self.painted.push(item);
    }
    // Position is the centre of the bottom face.
    pub fn block(&mut self, [x, y, z]: P, [w, d, h]: P, color: u32) {
        let mut pts = vec![];
        for t in [z, z + h] {
            for (u, v) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                pts.push([x + u * w, y + v * d, t])
            }
        }
        self.shell(pts, color)
    }
    pub fn frustum(&mut self, bottom: (f64, f64), top: (f64, f64), color: u32) {
        let mut points = Vec::new();
        for (z, r) in [bottom, top] {
            for i in 0..24 {
                let (s, c) = (std::f64::consts::TAU * i as f64 / 24.).sin_cos();
                points.push([r * c, r * s, z]);
            }
        }
        self.shell(points, color);
    }
    pub fn round(&mut self, p: P, r: f64, h: f64, c: u32) {
        self.bar(p, [p[0], p[1], p[2] + h], r, c)
    }
    pub fn bar(&mut self, a: P, b: P, r: f64, c: u32) {
        let z = unit(vector(a, b));
        let x = unit(cross(
            z,
            if z[2].abs() > 0.9 {
                [0., 1., 0.]
            } else {
                [0., 0., 1.]
            },
        ));
        let y = cross(z, x);
        let sides = if r < 0.5 { 8 } else { 24 };
        let mut pts = vec![];
        for p in [a, b] {
            for i in 0..sides {
                let (s, t) = (std::f64::consts::TAU * i as f64 / sides as f64).sin_cos();
                pts.push(std::array::from_fn(|k| p[k] + r * (t * x[k] + s * y[k])));
            }
        }
        self.shell(pts, c)
    }
    pub fn finish(mut self, name: &str) -> String {
        let mm = self.add("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))".into());
        let rad = self.add("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))".into());
        let sr = self.add("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())".into());
        let unc = self.add(format!(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-6),{mm},'distance_accuracy_value','')"
        ));
        let ctx=self.add(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT(({unc})) GLOBAL_UNIT_ASSIGNED_CONTEXT(({mm},{rad},{sr})) REPRESENTATION_CONTEXT('','3D'))"));
        let shape = self.add(format!(
            "FACETED_BREP_SHAPE_REPRESENTATION('{}',({}),{ctx})",
            name,
            self.bodies.join(",")
        ));
        self.add(format!(
            "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({}),{ctx})",
            self.painted.join(",")
        ));
        let app = self.add("APPLICATION_CONTEXT('automotive design')".into());
        self.add(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,{app})"));
        let pc = self.add(format!("PRODUCT_CONTEXT('',{app},'mechanical')"));
        let prod = self.add(format!("PRODUCT('{name}','{name}','',({pc}))"));
        let form = self.add(format!("PRODUCT_DEFINITION_FORMATION('1','',{prod})"));
        let dc = self.add(format!(
            "PRODUCT_DEFINITION_CONTEXT('part definition',{app},'design')"
        ));
        let part = self.add(format!("PRODUCT_DEFINITION('design','',{form},{dc})"));
        let ps = self.add(format!("PRODUCT_DEFINITION_SHAPE('','',{part})"));
        self.add(format!("SHAPE_DEFINITION_REPRESENTATION({ps},{shape})"));
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('NODALAB THT reference'),'2;1');\nFILE_NAME('{name}.stp','2026-12-25T00:00:00',('NODALAB'),('NODALAB'),'NODALAB','NODALAB','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
            self.data
        )
    }
}
