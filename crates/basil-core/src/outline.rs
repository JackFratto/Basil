//! Closed outlines in plan (world `[x, y]`, meters): a smooth curve through a few points, as the
//! Draw tool's terrain is drawn, and what the rest of the engine needs from one (is a point
//! inside it, its area, its triangles).
//!
//! Pure and deterministic: the same points always give the same curve, so a landform drawn once
//! is drawn the same everywhere.

/// A plan point `[x, y]` (meters).
pub type Point = [f64; 2];

/// Samples per meter of curve, and the most and fewest per span between two points.
const PER_METER: f64 = 2.0;
const MOST: usize = 48;
const FEWEST: usize = 4;

/// The closed curve through `points` in order, as a polygon. It passes through every point,
/// smoothly (a Catmull-Rom spline) except at points where `corners` is true, which are sharp:
/// both spans meeting there arrive straight. A span between two corners is a straight line, so
/// a shape of all corners is the polygon itself. `corners` may be shorter than `points` (the
/// rest are smooth). Fewer than three points come back as they are.
pub fn closed_curve(points: &[Point], corners: &[bool]) -> Vec<Point> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let sharp = |i: usize| corners.get(i % n).copied().unwrap_or(false);
    let p = |i: usize| points[i % n];
    // The tangent at each point: none at a corner (the curve arrives straight), else half the
    // chord between its neighbors.
    let tangent = |i: usize| {
        if sharp(i) {
            [0.0, 0.0]
        } else {
            let (a, b) = (p(i + n - 1), p(i + 1));
            [(b[0] - a[0]) * 0.5, (b[1] - a[1]) * 0.5]
        }
    };
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (p(i), p(i + 1));
        out.push(a);
        if sharp(i) && sharp(i + 1) {
            continue;
        }
        let (ta, tb) = (tangent(i), tangent(i + 1));
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let steps = ((len * PER_METER).ceil() as usize).clamp(FEWEST, MOST);
        for k in 1..steps {
            let t = k as f64 / steps as f64;
            let (t2, t3) = (t * t, t * t * t);
            // Cubic Hermite basis.
            let (h00, h10) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t);
            let (h01, h11) = (-2.0 * t3 + 3.0 * t2, t3 - t2);
            out.push([
                h00 * a[0] + h10 * ta[0] + h01 * b[0] + h11 * tb[0],
                h00 * a[1] + h10 * ta[1] + h01 * b[1] + h11 * tb[1],
            ]);
        }
    }
    out
}

/// Twice the signed area of `polygon`: positive when its points run counter-clockwise.
pub fn signed_area2(polygon: &[Point]) -> f64 {
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

/// The area of `polygon` (m²), whichever way it runs.
pub fn area(polygon: &[Point]) -> f64 {
    signed_area2(polygon).abs() * 0.5
}

/// Whether `p` is inside `polygon` (even-odd rule; on the boundary may go either way).
pub fn contains(polygon: &[Point], p: Point) -> bool {
    let n = polygon.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// How far `p` is from the nearest point on `polygon`'s outline (meters), inside it or out.
pub fn distance(polygon: &[Point], p: Point) -> f64 {
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            let (d, e) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
            let len2 = d[0] * d[0] + d[1] * d[1];
            let t = if len2 > 0.0 {
                ((d[0] * e[0] + d[1] * e[1]) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (e[0] - t * d[0]).hypot(e[1] - t * d[1])
        })
        .fold(f64::INFINITY, f64::min)
}

/// Triangles covering a simple polygon, as indices into it, each counter-clockwise (ear
/// clipping). A polygon that crosses itself gets as many triangles as can be found.
pub fn triangulate(polygon: &[Point]) -> Vec<[usize; 3]> {
    let n = polygon.len();
    if n < 3 {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if signed_area2(polygon) < 0.0 {
        idx.reverse();
    }
    let cross = |o: Point, a: Point, b: Point| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let ear = (0..m).find(|&i| {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (polygon[ia], polygon[ib], polygon[ic]);
            if cross(a, b, c) <= 1e-12 {
                return false; // reflex or flat
            }
            // No other point inside the triangle.
            !idx.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let q = polygon[j];
                cross(a, b, q) >= 0.0 && cross(b, c, q) >= 0.0 && cross(c, a, q) >= 0.0
            })
        });
        match ear {
            Some(i) => {
                let m = idx.len();
                out.push([idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]]);
                idx.remove(i);
            }
            // Only flat or crossing corners left: drop the flattest and go on.
            None => {
                let m = idx.len();
                let flattest = (0..m)
                    .min_by(|&i, &j| {
                        let k = |i: usize| {
                            cross(
                                polygon[idx[(i + m - 1) % m]],
                                polygon[idx[i]],
                                polygon[idx[(i + 1) % m]],
                            )
                            .abs()
                        };
                        k(i).total_cmp(&k(j))
                    })
                    .unwrap_or(0);
                idx.remove(flattest);
            }
        }
    }
    if idx.len() == 3 && cross(polygon[idx[0]], polygon[idx[1]], polygon[idx[2]]) > 0.0 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [Point; 4] = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];

    #[test]
    fn distance_is_to_the_nearest_edge_or_corner() {
        let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        for (p, d) in [
            ([2.0, 1.0], 1.0),
            ([2.0, -3.0], 3.0),
            ([7.0, 8.0], 5.0),
            ([4.0, 2.0], 0.0),
        ] {
            assert!((distance(&square, p) - d).abs() < 1e-12, "{p:?}");
        }
        assert_eq!(distance(&[[1.0, 1.0]], [1.0, 3.0]), 2.0, "a point");
    }

    #[test]
    fn corners_make_straight_spans_and_smooth_points_curve_through() {
        let sharp = closed_curve(&SQUARE, &[true; 4]);
        assert_eq!(sharp, SQUARE.to_vec(), "all corners: the polygon itself");
        let smooth = closed_curve(&SQUARE, &[]);
        assert!(smooth.len() > 16);
        for p in SQUARE {
            assert!(smooth.contains(&p), "passes through {p:?}");
        }
        // Rounder than the square: some of it bulges outside, and its area differs.
        assert!(smooth.iter().any(|p| p[0] < -0.1 || p[0] > 4.1));
        assert!((area(&smooth) - 16.0).abs() > 0.5);
        assert_eq!(closed_curve(&SQUARE, &[]), smooth, "deterministic");
    }

    #[test]
    fn inside_area_and_triangles_agree() {
        assert!(contains(&SQUARE, [1.0, 3.0]));
        assert!(!contains(&SQUARE, [5.0, 1.0]));
        assert_eq!(area(&SQUARE), 16.0);
        // An L, either way round: its triangles cover exactly its area, all counter-clockwise.
        let l = [
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 2.0],
            [2.0, 2.0],
            [2.0, 6.0],
            [0.0, 6.0],
        ];
        for poly in [l.to_vec(), l.iter().rev().copied().collect::<Vec<_>>()] {
            let tris = triangulate(&poly);
            assert_eq!(tris.len(), poly.len() - 2);
            let covered: f64 = tris
                .iter()
                .map(|t| {
                    let tri = [poly[t[0]], poly[t[1]], poly[t[2]]];
                    assert!(signed_area2(&tri) > 0.0);
                    area(&tri)
                })
                .sum();
            assert!((covered - area(&poly)).abs() < 1e-9, "{covered}");
        }
        // A smooth blob too.
        let blob = closed_curve(&[[0.0, 0.0], [8.0, 1.0], [6.0, 7.0], [1.0, 5.0]], &[]);
        let covered: f64 = triangulate(&blob)
            .iter()
            .map(|t| area(&[blob[t[0]], blob[t[1]], blob[t[2]]]))
            .sum();
        assert!((covered - area(&blob)).abs() < 1e-6);
    }
}
