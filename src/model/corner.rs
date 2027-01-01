//! Rounding a corner between two edges.

use super::*;

impl Model {
    /// Draws a rounding from one edge at `v` to another, given from end to end, and cuts
    /// the corner off. Where the corner also belongs to other faces, such as the walls
    /// of a box, only the curve is drawn. Returns whether the corner was cut.
    pub fn round_corner(&mut self, v: DVec3, arc: &[DVec3]) -> bool {
        self.with_pen(self.next_group(), |m| {
            let done = m.cut_corner(v, arc).is_some();
            if !done {
                let segs: Vec<_> = arc.windows(2).map(|w| (w[0], w[1])).collect();
                m.draw(&segs, true);
            }
            done
        })
    }
    fn cut_corner(&mut self, v: DVec3, arc: &[DVec3]) -> Option<()> {
        let mut rim = arc.to_vec();
        rim.push(v);
        let n = newell(&rim).try_normalize()?;
        let pl = Plane::new(v, n);
        let v = self.vertex_at(v)?;
        for w in arc.windows(2) {
            self.insert_segment(w[0], w[1], false, true);
        }
        let legs = [arc.first()?, arc.last()?].map(|p| self.lookup.get(&key(v, self.vertex_at(*p)?)).copied());
        let legs = HashSet::from([legs[0]?, legs[1]?]);
        // Faces divided by the curve; nothing is closed by it.
        self.replan(&pl, &HashSet::new(), &[]);
        let piece = self.faces().find(|(_, f)| {
            f.loops.len() == 1
                && f.loops[0].len() == rim.len()
                && f.loops[0].iter().all(|&w| rim.iter().any(|p| p.distance(self.v(w)) < EPS))
        });
        let piece = piece.map(|x| x.0);
        let ef = self.edge_faces();
        let mut beside: Vec<u32> = legs.iter().filter_map(|e| ef.get(e)).flatten().copied().collect();
        beside.retain(|g| Some(*g) != piece);
        match (piece, &beside[..]) {
            (_, []) => piece.into_iter().for_each(|i| _ = self.faces.take(i as usize)),
            (_, &[g, h]) if g == h => {
                let g = self.face(g)?.clone();
                if !g.loops[0].iter().all(|&w| pl.contains(self.v(w))) {
                    return None;
                }
                // What is cut off joins the face on the other side and takes on its look.
                if let Some(i) = piece {
                    self.faces.take(i as usize);
                }
                self.replan(&pl, &HashSet::new(), &[Patch { loops: vec![rim], n: g.n, color: g.color, union: true }]);
            }
            _ => return None,
        }
        self.erase_edges(&legs);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    /// Quarter circle of radius 0.5 rounding the corner of the unit square at the origin.
    fn arc(z: f64) -> Vec<DVec3> {
        (0..=8)
            .map(|i| {
                let (s, c) = (i as f64 / 8.0 * FRAC_PI_2).sin_cos();
                p(0.5 - 0.5 * s, 0.5 - 0.5 * c, z)
            })
            .collect()
    }
    /// Area between the corner and that curve.
    fn cut() -> f64 {
        0.25 - 8.0 * 0.5 * 0.25 * (FRAC_PI_2 / 8.0).sin()
    }
    fn area(m: &Model) -> f64 {
        m.faces().map(|(_, f)| m.area(f)).sum()
    }

    #[test]
    fn rounds_a_sheet_and_keeps_its_colour() {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 1., 1., 0.);
        let f = m.faces().next().unwrap().0;
        m.paint(f, Some([1, 2, 3].into()));
        assert!(m.round_corner(DVec3::ZERO, &arc(0.)));
        assert_eq!(count(&m), (12, 12, 1));
        assert!((area(&m) - 1.0 + cut()).abs() < 1e-9);
        assert_eq!(m.faces().next().unwrap().1.color.front, Some([1, 2, 3].into()));
        assert_eq!(m.edges().filter(|(_, e)| e.curve).count(), 8);
    }

    #[test]
    fn rounds_bare_edges_and_holes() {
        let mut m = Model::default();
        m.draw(&[(p(1., 0., 0.), p(0., 0., 0.)), (p(0., 0., 0.), p(0., 1., 0.))], false);
        assert!(m.round_corner(DVec3::ZERO, &arc(0.)));
        assert_eq!(count(&m), (11, 10, 0));

        // A hole gets smaller, the face around it larger.
        let mut m = Model::default();
        rect(&mut m, -1., -1., 2., 2., 0.);
        rect(&mut m, 0., 0., 1., 1., 0.);
        let f = look(&m, p(0.53, 0.52, 9.), p(0.53, 0.52, 0.));
        m.erase_faces([f]);
        assert!(m.round_corner(DVec3::ZERO, &arc(0.)));
        assert_eq!(count(&m).2, 1);
        assert!((area(&m) - 8.0 - cut()).abs() < 1e-9);
    }

    #[test]
    fn on_a_box_only_the_curve_is_drawn() {
        let mut m = cube();
        assert!(!m.round_corner(p(0., 0., 2.), &arc(2.)));
        solid(&m, 8.0);
        assert_eq!(count(&m).2, 7);
        // Pushing the piece down rounds the box.
        let f = look(&m, p(0.05, 0.06, 9.), p(0.05, 0.06, 0.));
        m.push_pull(f, -2.0);
        solid(&m, 8.0 - 2.0 * cut());
    }
}
