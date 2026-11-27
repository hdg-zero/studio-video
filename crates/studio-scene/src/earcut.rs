//! Polygon triangulation: three.js r160's port of mapbox/earcut 2.2.4 (ISC, © Mapbox), ported
//! line for line so that shapes give the same triangles in the same order.
//!
//! The doubly linked lists of the original live in an arena (`Vec<Node>`) and links are indices.

#[derive(Debug, Clone)]
struct Node {
    /// Index of the vertex in the flat input (`x` at `i`, `y` at `i + 1`).
    i: usize,
    x: f64,
    y: f64,
    prev: usize,
    next: usize,
    z: i32,
    prev_z: Option<usize>,
    next_z: Option<usize>,
    steiner: bool,
}

struct Earcut {
    nodes: Vec<Node>,
    triangles: Vec<usize>,
    dim: usize,
}

/// `Earcut.triangulate(data, holeIndices)`: indices of the vertices of each triangle, three by
/// three, for a flat list of 2-D vertices whose holes start at `hole_indices` (in vertices).
pub fn triangulate(data: &[f64], hole_indices: &[usize]) -> Vec<usize> {
    let dim = 2;
    let has_holes = !hole_indices.is_empty();
    let outer_len = if has_holes { hole_indices[0] * dim } else { data.len() };
    let mut e = Earcut { nodes: Vec::new(), triangles: Vec::new(), dim };
    let Some(mut outer) = e.linked_list(data, 0, outer_len, true) else {
        return e.triangles;
    };
    if e.nodes[outer].next == e.nodes[outer].prev {
        return e.triangles;
    }
    if has_holes {
        outer = e.eliminate_holes(data, hole_indices, outer);
    }
    let (mut min_x, mut min_y, mut inv_size) = (0.0, 0.0, 0.0);
    if data.len() > 80 * dim {
        let (mut max_x, mut max_y);
        min_x = data[0];
        max_x = data[0];
        min_y = data[1];
        max_y = data[1];
        for i in (dim..outer_len).step_by(dim) {
            let (x, y) = (data[i], data[i + 1]);
            if x < min_x {
                min_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if x > max_x {
                max_x = x;
            }
            if y > max_y {
                max_y = y;
            }
        }
        inv_size = f64::max(max_x - min_x, max_y - min_y);
        inv_size = if inv_size == 0.0 { 0.0 } else { 32767.0 / inv_size };
    }
    e.earcut_linked(Some(outer), min_x, min_y, inv_size, 0);
    e.triangles
}

#[allow(clippy::too_many_arguments, reason = "earcut's signature")]
fn point_in_triangle(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, px: f64, py: f64) -> bool {
    (cx - px) * (ay - py) >= (ax - px) * (cy - py)
        && (ax - px) * (by - py) >= (bx - px) * (ay - py)
        && (bx - px) * (cy - py) >= (cx - px) * (by - py)
}

fn sign(num: f64) -> i32 {
    if num > 0.0 {
        1
    } else if num < 0.0 {
        -1
    } else {
        0
    }
}

fn z_order(x: f64, y: f64, min_x: f64, min_y: f64, inv_size: f64) -> i32 {
    // `| 0` truncates; the values are in [0, 32767]
    let mut x = ((x - min_x) * inv_size) as i32;
    let mut y = ((y - min_y) * inv_size) as i32;
    x = (x | (x << 8)) & 0x00FF_00FF;
    x = (x | (x << 4)) & 0x0F0F_0F0F;
    x = (x | (x << 2)) & 0x3333_3333;
    x = (x | (x << 1)) & 0x5555_5555;
    y = (y | (y << 8)) & 0x00FF_00FF;
    y = (y | (y << 4)) & 0x0F0F_0F0F;
    y = (y | (y << 2)) & 0x3333_3333;
    y = (y | (y << 1)) & 0x5555_5555;
    x | (y << 1)
}

impl Earcut {
    fn n(&self, p: usize) -> &Node {
        &self.nodes[p]
    }
    fn next(&self, p: usize) -> usize {
        self.nodes[p].next
    }
    fn prev(&self, p: usize) -> usize {
        self.nodes[p].prev
    }

    fn area(&self, p: usize, q: usize, r: usize) -> f64 {
        let (p, q, r) = (self.n(p), self.n(q), self.n(r));
        (q.y - p.y) * (r.x - q.x) - (q.x - p.x) * (r.y - q.y)
    }

    fn equals(&self, a: usize, b: usize) -> bool {
        self.n(a).x == self.n(b).x && self.n(a).y == self.n(b).y
    }

    fn signed_area(data: &[f64], start: usize, end: usize, dim: usize) -> f64 {
        let mut sum = 0.0;
        let mut j = end - dim;
        for i in (start..end).step_by(dim) {
            sum += (data[j] - data[i]) * (data[i + 1] + data[j + 1]);
            j = i;
        }
        sum
    }

    fn linked_list(&mut self, data: &[f64], start: usize, end: usize, clockwise: bool) -> Option<usize> {
        let dim = self.dim;
        let mut last = None;
        if end <= start {
            return None;
        }
        if clockwise == (Self::signed_area(data, start, end, dim) > 0.0) {
            for i in (start..end).step_by(dim) {
                last = Some(self.insert_node(i, data[i], data[i + 1], last));
            }
        } else {
            let mut i = end - dim;
            loop {
                last = Some(self.insert_node(i, data[i], data[i + 1], last));
                if i < start + dim {
                    break;
                }
                i -= dim;
            }
        }
        if let Some(l) = last
            && self.equals(l, self.next(l))
        {
            self.remove_node(l);
            last = Some(self.next(l));
        }
        last
    }

    fn filter_points(&mut self, start: usize, end: Option<usize>) -> usize {
        let mut end = end.unwrap_or(start);
        let mut p = start;
        loop {
            let mut again = false;
            if !self.n(p).steiner && (self.equals(p, self.next(p)) || self.area(self.prev(p), p, self.next(p)) == 0.0) {
                self.remove_node(p);
                p = self.prev(p);
                end = p;
                if p == self.next(p) {
                    break;
                }
                again = true;
            } else {
                p = self.next(p);
            }
            if !(again || p != end) {
                break;
            }
        }
        end
    }

    fn earcut_linked(&mut self, ear: Option<usize>, min_x: f64, min_y: f64, inv_size: f64, pass: u8) {
        let Some(mut ear) = ear else { return };
        if pass == 0 && inv_size != 0.0 {
            self.index_curve(ear, min_x, min_y, inv_size);
        }
        let mut stop = ear;
        while self.prev(ear) != self.next(ear) {
            let prev = self.prev(ear);
            let next = self.next(ear);
            let is_ear =
                if inv_size == 0.0 { self.is_ear(ear) } else { self.is_ear_hashed(ear, min_x, min_y, inv_size) };
            if is_ear {
                let dim = self.dim;
                self.triangles.extend([self.n(prev).i / dim, self.n(ear).i / dim, self.n(next).i / dim]);
                self.remove_node(ear);
                ear = self.next(next);
                stop = self.next(next);
                continue;
            }
            ear = next;
            if ear == stop {
                match pass {
                    0 => {
                        let f = self.filter_points(ear, None);
                        self.earcut_linked(Some(f), min_x, min_y, inv_size, 1);
                    }
                    1 => {
                        let f = self.filter_points(ear, None);
                        let ear = self.cure_local_intersections(f);
                        self.earcut_linked(Some(ear), min_x, min_y, inv_size, 2);
                    }
                    _ => self.split_earcut(ear, min_x, min_y, inv_size),
                }
                break;
            }
        }
    }

    fn in_box(&self, p: usize, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
        let n = self.n(p);
        n.x >= x0 && n.x <= x1 && n.y >= y0 && n.y <= y1
    }

    /// The bounding box of the triangle (a, b, c), as earcut computes it.
    fn triangle_box(&self, a: usize, b: usize, c: usize) -> (f64, f64, f64, f64) {
        let (ax, bx, cx) = (self.n(a).x, self.n(b).x, self.n(c).x);
        let (ay, by, cy) = (self.n(a).y, self.n(b).y, self.n(c).y);
        let x0 = if ax < bx {
            if ax < cx { ax } else { cx }
        } else if bx < cx {
            bx
        } else {
            cx
        };
        let y0 = if ay < by {
            if ay < cy { ay } else { cy }
        } else if by < cy {
            by
        } else {
            cy
        };
        let x1 = if ax > bx {
            if ax > cx { ax } else { cx }
        } else if bx > cx {
            bx
        } else {
            cx
        };
        let y1 = if ay > by {
            if ay > cy { ay } else { cy }
        } else if by > cy {
            by
        } else {
            cy
        };
        (x0, y0, x1, y1)
    }

    fn in_triangle(&self, a: usize, b: usize, c: usize, p: usize) -> bool {
        let (a, b, c, p) = (self.n(a), self.n(b), self.n(c), self.n(p));
        point_in_triangle(a.x, a.y, b.x, b.y, c.x, c.y, p.x, p.y)
    }

    fn is_ear(&self, ear: usize) -> bool {
        let (a, b, c) = (self.prev(ear), ear, self.next(ear));
        if self.area(a, b, c) >= 0.0 {
            return false;
        }
        let (x0, y0, x1, y1) = self.triangle_box(a, b, c);
        let mut p = self.next(c);
        while p != a {
            if self.in_box(p, x0, y0, x1, y1)
                && self.in_triangle(a, b, c, p)
                && self.area(self.prev(p), p, self.next(p)) >= 0.0
            {
                return false;
            }
            p = self.next(p);
        }
        true
    }

    fn blocks(&self, p: usize, a: usize, b: usize, c: usize, bbox: (f64, f64, f64, f64)) -> bool {
        let (x0, y0, x1, y1) = bbox;
        self.in_box(p, x0, y0, x1, y1)
            && p != a
            && p != c
            && self.in_triangle(a, b, c, p)
            && self.area(self.prev(p), p, self.next(p)) >= 0.0
    }

    fn is_ear_hashed(&self, ear: usize, min_x: f64, min_y: f64, inv_size: f64) -> bool {
        let (a, b, c) = (self.prev(ear), ear, self.next(ear));
        if self.area(a, b, c) >= 0.0 {
            return false;
        }
        let bbox = self.triangle_box(a, b, c);
        let (x0, y0, x1, y1) = bbox;
        let min_z = z_order(x0, y0, min_x, min_y, inv_size);
        let max_z = z_order(x1, y1, min_x, min_y, inv_size);
        let mut p = self.n(ear).prev_z;
        let mut n = self.n(ear).next_z;
        while let (Some(pp), Some(nn)) = (p, n) {
            if !(self.n(pp).z >= min_z && self.n(nn).z <= max_z) {
                break;
            }
            if self.blocks(pp, a, b, c, bbox) {
                return false;
            }
            p = self.n(pp).prev_z;
            if self.blocks(nn, a, b, c, bbox) {
                return false;
            }
            n = self.n(nn).next_z;
        }
        while let Some(pp) = p {
            if self.n(pp).z < min_z {
                break;
            }
            if self.blocks(pp, a, b, c, bbox) {
                return false;
            }
            p = self.n(pp).prev_z;
        }
        while let Some(nn) = n {
            if self.n(nn).z > max_z {
                break;
            }
            if self.blocks(nn, a, b, c, bbox) {
                return false;
            }
            n = self.n(nn).next_z;
        }
        true
    }

    fn cure_local_intersections(&mut self, start: usize) -> usize {
        let mut start = start;
        let mut p = start;
        loop {
            let a = self.prev(p);
            let b = self.next(self.next(p));
            if !self.equals(a, b)
                && self.intersects(a, p, self.next(p), b)
                && self.locally_inside(a, b)
                && self.locally_inside(b, a)
            {
                let dim = self.dim;
                self.triangles.extend([self.n(a).i / dim, self.n(p).i / dim, self.n(b).i / dim]);
                self.remove_node(p);
                self.remove_node(self.next(p));
                p = b;
                start = b;
            }
            p = self.next(p);
            if p == start {
                break;
            }
        }
        self.filter_points(p, None)
    }

    fn split_earcut(&mut self, start: usize, min_x: f64, min_y: f64, inv_size: f64) {
        let mut a = start;
        loop {
            let mut b = self.next(self.next(a));
            while b != self.prev(a) {
                if self.n(a).i != self.n(b).i && self.is_valid_diagonal(a, b) {
                    let mut c = self.split_polygon(a, b);
                    a = self.filter_points(a, Some(self.next(a)));
                    c = self.filter_points(c, Some(self.next(c)));
                    self.earcut_linked(Some(a), min_x, min_y, inv_size, 0);
                    self.earcut_linked(Some(c), min_x, min_y, inv_size, 0);
                    return;
                }
                b = self.next(b);
            }
            a = self.next(a);
            if a == start {
                break;
            }
        }
    }

    fn eliminate_holes(&mut self, data: &[f64], hole_indices: &[usize], outer: usize) -> usize {
        let dim = self.dim;
        let mut queue = Vec::with_capacity(hole_indices.len());
        let len = hole_indices.len();
        for i in 0..len {
            let start = hole_indices[i] * dim;
            let end = if i < len - 1 { hole_indices[i + 1] * dim } else { data.len() };
            let Some(list) = self.linked_list(data, start, end, false) else { continue };
            if list == self.next(list) {
                self.nodes[list].steiner = true;
            }
            queue.push(self.get_leftmost(list));
        }
        // Array.prototype.sort is stable; compareX is a.x - b.x
        queue.sort_by(|&a, &b| {
            let d = self.n(a).x - self.n(b).x;
            d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut outer = outer;
        for hole in queue {
            outer = self.eliminate_hole(hole, outer);
        }
        outer
    }

    fn eliminate_hole(&mut self, hole: usize, outer: usize) -> usize {
        let Some(bridge) = self.find_hole_bridge(hole, outer) else { return outer };
        let bridge_reverse = self.split_polygon(bridge, hole);
        self.filter_points(bridge_reverse, Some(self.next(bridge_reverse)));
        self.filter_points(bridge, Some(self.next(bridge)))
    }

    fn find_hole_bridge(&self, hole: usize, outer: usize) -> Option<usize> {
        let mut p = outer;
        let mut qx = f64::NEG_INFINITY;
        let mut m = None;
        let (hx, hy) = (self.n(hole).x, self.n(hole).y);
        loop {
            let (pn, nn) = (self.n(p), self.n(self.next(p)));
            if hy <= pn.y && hy >= nn.y && nn.y != pn.y {
                let x = pn.x + (hy - pn.y) * (nn.x - pn.x) / (nn.y - pn.y);
                if x <= hx && x > qx {
                    qx = x;
                    let mm = if pn.x < nn.x { p } else { self.next(p) };
                    m = Some(mm);
                    if x == hx {
                        return m;
                    }
                }
            }
            p = self.next(p);
            if p == outer {
                break;
            }
        }
        let mut m = m?;
        let stop = m;
        let (mx, my) = (self.n(m).x, self.n(m).y);
        let mut tan_min = f64::INFINITY;
        p = m;
        loop {
            let (px, py) = (self.n(p).x, self.n(p).y);
            if hx >= px
                && px >= mx
                && hx != px
                && point_in_triangle(
                    if hy < my { hx } else { qx },
                    hy,
                    mx,
                    my,
                    if hy < my { qx } else { hx },
                    hy,
                    px,
                    py,
                )
            {
                let tan = (hy - py).abs() / (hx - px);
                if self.locally_inside(p, hole)
                    && (tan < tan_min
                        || (tan == tan_min
                            && (px > self.n(m).x || (px == self.n(m).x && self.sector_contains_sector(m, p)))))
                {
                    m = p;
                    tan_min = tan;
                }
            }
            p = self.next(p);
            if p == stop {
                break;
            }
        }
        Some(m)
    }

    fn sector_contains_sector(&self, m: usize, p: usize) -> bool {
        self.area(self.prev(m), m, self.prev(p)) < 0.0 && self.area(self.next(p), m, self.next(m)) < 0.0
    }

    fn index_curve(&mut self, start: usize, min_x: f64, min_y: f64, inv_size: f64) {
        let mut p = start;
        loop {
            if self.nodes[p].z == 0 {
                self.nodes[p].z = z_order(self.nodes[p].x, self.nodes[p].y, min_x, min_y, inv_size);
            }
            self.nodes[p].prev_z = Some(self.prev(p));
            self.nodes[p].next_z = Some(self.next(p));
            p = self.next(p);
            if p == start {
                break;
            }
        }
        let pz = self.nodes[p].prev_z.expect("set above");
        self.nodes[pz].next_z = None;
        self.nodes[p].prev_z = None;
        self.sort_linked(p);
    }

    fn sort_linked(&mut self, list: usize) {
        let mut list = Some(list);
        let mut in_size = 1;
        loop {
            let mut p = list;
            list = None;
            let mut tail: Option<usize> = None;
            let mut num_merges = 0;
            while let Some(pp) = p {
                num_merges += 1;
                let mut q = Some(pp);
                let mut p_size = 0;
                for _ in 0..in_size {
                    p_size += 1;
                    q = q.and_then(|q| self.nodes[q].next_z);
                    if q.is_none() {
                        break;
                    }
                }
                let mut q_size = in_size;
                let mut p_cur = Some(pp);
                while p_size > 0 || (q_size > 0 && q.is_some()) {
                    let e;
                    let take_p = p_size != 0
                        && (q_size == 0
                            || q.is_none()
                            || self.nodes[p_cur.expect("p_size > 0")].z <= self.nodes[q.expect("checked")].z);
                    if take_p {
                        e = p_cur.expect("p_size > 0");
                        p_cur = self.nodes[e].next_z;
                        p_size -= 1;
                    } else {
                        e = q.expect("q is some");
                        q = self.nodes[e].next_z;
                        q_size -= 1;
                    }
                    match tail {
                        Some(t) => self.nodes[t].next_z = Some(e),
                        None => list = Some(e),
                    }
                    self.nodes[e].prev_z = tail;
                    tail = Some(e);
                }
                p = q;
            }
            if let Some(t) = tail {
                self.nodes[t].next_z = None;
            }
            in_size *= 2;
            if num_merges <= 1 {
                break;
            }
        }
    }

    fn get_leftmost(&self, start: usize) -> usize {
        let mut p = start;
        let mut leftmost = start;
        loop {
            let (pn, ln) = (self.n(p), self.n(leftmost));
            if pn.x < ln.x || (pn.x == ln.x && pn.y < ln.y) {
                leftmost = p;
            }
            p = self.next(p);
            if p == start {
                break;
            }
        }
        leftmost
    }

    fn is_valid_diagonal(&self, a: usize, b: usize) -> bool {
        let bi = self.n(b).i;
        self.n(self.next(a)).i != bi
            && self.n(self.prev(a)).i != bi
            && !self.intersects_polygon(a, b)
            && ((self.locally_inside(a, b)
                && self.locally_inside(b, a)
                && self.middle_inside(a, b)
                // JavaScript truthiness: a non-zero area (NaN is falsy)
                && (truthy(self.area(self.prev(a), a, self.prev(b))) || truthy(self.area(a, self.prev(b), b))))
                || (self.equals(a, b)
                    && self.area(self.prev(a), a, self.next(a)) > 0.0
                    && self.area(self.prev(b), b, self.next(b)) > 0.0))
    }

    fn on_segment(&self, p: usize, q: usize, r: usize) -> bool {
        let (p, q, r) = (self.n(p), self.n(q), self.n(r));
        q.x <= p.x.max(r.x) && q.x >= p.x.min(r.x) && q.y <= p.y.max(r.y) && q.y >= p.y.min(r.y)
    }

    fn intersects(&self, p1: usize, q1: usize, p2: usize, q2: usize) -> bool {
        let o1 = sign(self.area(p1, q1, p2));
        let o2 = sign(self.area(p1, q1, q2));
        let o3 = sign(self.area(p2, q2, p1));
        let o4 = sign(self.area(p2, q2, q1));
        (o1 != o2 && o3 != o4)
            || (o1 == 0 && self.on_segment(p1, p2, q1))
            || (o2 == 0 && self.on_segment(p1, q2, q1))
            || (o3 == 0 && self.on_segment(p2, p1, q2))
            || (o4 == 0 && self.on_segment(p2, q1, q2))
    }

    fn intersects_polygon(&self, a: usize, b: usize) -> bool {
        let (ai, bi) = (self.n(a).i, self.n(b).i);
        let mut p = a;
        loop {
            let (pi, pni) = (self.n(p).i, self.n(self.next(p)).i);
            if pi != ai && pni != ai && pi != bi && pni != bi && self.intersects(p, self.next(p), a, b) {
                return true;
            }
            p = self.next(p);
            if p == a {
                break;
            }
        }
        false
    }

    fn locally_inside(&self, a: usize, b: usize) -> bool {
        if self.area(self.prev(a), a, self.next(a)) < 0.0 {
            self.area(a, b, self.next(a)) >= 0.0 && self.area(a, self.prev(a), b) >= 0.0
        } else {
            self.area(a, b, self.prev(a)) < 0.0 || self.area(a, self.next(a), b) < 0.0
        }
    }

    fn middle_inside(&self, a: usize, b: usize) -> bool {
        let mut p = a;
        let mut inside = false;
        let px = (self.n(a).x + self.n(b).x) / 2.0;
        let py = (self.n(a).y + self.n(b).y) / 2.0;
        loop {
            let (pn, nn) = (self.n(p), self.n(self.next(p)));
            if ((pn.y > py) != (nn.y > py)) && nn.y != pn.y && (px < (nn.x - pn.x) * (py - pn.y) / (nn.y - pn.y) + pn.x)
            {
                inside = !inside;
            }
            p = self.next(p);
            if p == a {
                break;
            }
        }
        inside
    }

    fn new_node(&mut self, i: usize, x: f64, y: f64) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node { i, x, y, prev: id, next: id, z: 0, prev_z: None, next_z: None, steiner: false });
        id
    }

    fn split_polygon(&mut self, a: usize, b: usize) -> usize {
        let (ai, ax, ay) = (self.n(a).i, self.n(a).x, self.n(a).y);
        let (bi, bx, by) = (self.n(b).i, self.n(b).x, self.n(b).y);
        let a2 = self.new_node(ai, ax, ay);
        let b2 = self.new_node(bi, bx, by);
        let an = self.next(a);
        let bp = self.prev(b);
        self.nodes[a].next = b;
        self.nodes[b].prev = a;
        self.nodes[a2].next = an;
        self.nodes[an].prev = a2;
        self.nodes[b2].next = a2;
        self.nodes[a2].prev = b2;
        self.nodes[bp].next = b2;
        self.nodes[b2].prev = bp;
        b2
    }

    fn insert_node(&mut self, i: usize, x: f64, y: f64, last: Option<usize>) -> usize {
        let p = self.new_node(i, x, y);
        if let Some(last) = last {
            let ln = self.next(last);
            self.nodes[p].next = ln;
            self.nodes[p].prev = last;
            self.nodes[ln].prev = p;
            self.nodes[last].next = p;
        }
        p
    }

    fn remove_node(&mut self, p: usize) {
        let (prev, next) = (self.prev(p), self.next(p));
        self.nodes[next].prev = prev;
        self.nodes[prev].next = next;
        let (pz, nz) = (self.nodes[p].prev_z, self.nodes[p].next_z);
        if let Some(pz) = pz {
            self.nodes[pz].next_z = nz;
        }
        if let Some(nz) = nz {
            self.nodes[nz].prev_z = pz;
        }
    }
}

fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_and_hole() {
        assert_eq!(triangulate(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0], &[]), vec![2, 3, 0, 0, 1, 2]);
        let with_hole = [0.0, 0.0, 4.0, 0.0, 4.0, 4.0, 0.0, 4.0, 1.0, 1.0, 3.0, 1.0, 3.0, 3.0, 1.0, 3.0];
        assert_eq!(triangulate(&with_hole, &[4]).len(), 8 * 3);
    }
}
