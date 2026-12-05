//! A generic gamepad mesh and a small depth-buffered rasteriser for it.
//!
//! Cairo has no depth buffer, so painting polygons back to front breaks on a
//! concave shape such as a gamepad. The model is instead rasterised into an
//! image with a per-pixel depth test and painted as one surface.

use std::{f64::consts::TAU, sync::OnceLock};

use adw::gtk::cairo;

pub type Vec3 = [f64; 3];

/// One triangle in device coordinates: X right, Y up, Z toward the player.
#[derive(Clone, Copy)]
pub struct Triangle {
    pub points: [Vec3; 3],
    /// How far the base shade moves from the background toward the foreground.
    pub ink: f64,
}

/// Generic gamepad outline seen from above, x right and z toward the player.
/// Only the right half is listed; the left half mirrors it.
const OUTLINE: [(f64, f64); 13] = [
    (0.0, -0.42),
    (0.52, -0.42),
    (0.76, -0.37),
    (0.91, -0.22),
    (1.0, 0.02),
    (1.06, 0.34),
    (1.04, 0.62),
    (0.94, 0.8),
    (0.79, 0.84),
    (0.66, 0.72),
    (0.52, 0.44),
    (0.3, 0.32),
    (0.0, 0.32),
];
/// Height of the flat top face.
pub const TOP: f64 = 0.12;
/// Inward rounding of the body's upper and lower edges.
const BEVEL: f64 = 0.1;
const BODY_INK: f64 = 0.16;

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Vec3) -> Vec3 {
    let length = dot(a, a).sqrt();
    if length < 1e-12 {
        a
    } else {
        a.map(|v| v / length)
    }
}

/// The closed outline, smoothed with two rounds of corner cutting.
fn outline() -> Vec<(f64, f64)> {
    let mut points: Vec<_> = OUTLINE[..OUTLINE.len() - 1].to_vec();
    // Mirror the half outline, sharing the points on the centre line.
    points.extend(OUTLINE[1..].iter().rev().map(|&(x, z)| (-x, z)));
    for _ in 0..2 {
        points = (0..points.len())
            .flat_map(|i| {
                let a = points[i];
                let b = points[(i + 1) % points.len()];
                [
                    (0.75 * a.0 + 0.25 * b.0, 0.75 * a.1 + 0.25 * b.1),
                    (0.25 * a.0 + 0.75 * b.0, 0.25 * a.1 + 0.75 * b.1),
                ]
            })
            .collect();
    }
    points
}

fn signed_area(polygon: &[(f64, f64)]) -> f64 {
    (0..polygon.len())
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0
}

/// Unit outward normal at each vertex of a closed polygon.
fn vertex_normals(polygon: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let sign = signed_area(polygon).signum();
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let prev = polygon[(i + n - 1) % n];
            let next = polygon[(i + 1) % n];
            let (dx, dz) = (next.0 - prev.0, next.1 - prev.1);
            let length = dx.hypot(dz).max(1e-12);
            (sign * dz / length, -sign * dx / length)
        })
        .collect()
}

/// Triangulates a simple polygon by ear clipping. Returns vertex indices.
fn triangulate(polygon: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let sign = signed_area(polygon).signum();
    let turn = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)) * sign
    };
    let mut remaining: Vec<usize> = (0..polygon.len()).collect();
    let mut triangles = Vec::new();
    while remaining.len() > 3 {
        let n = remaining.len();
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [
                remaining[(i + n - 1) % n],
                remaining[i],
                remaining[(i + 1) % n],
            ];
            let (pa, pb, pc) = (polygon[a], polygon[b], polygon[c]);
            turn(pa, pb, pc) > 1e-12
                && remaining.iter().all(|&other| {
                    [a, b, c].contains(&other) || {
                        let p = polygon[other];
                        !(turn(pa, pb, p) >= 0.0
                            && turn(pb, pc, p) >= 0.0
                            && turn(pc, pa, p) >= 0.0)
                    }
                })
        });
        // A degenerate remainder is closed with a fan rather than looping.
        let i = ear.unwrap_or(1);
        triangles.push([
            remaining[(i + n - 1) % n],
            remaining[i],
            remaining[(i + 1) % n],
        ]);
        remaining.remove(i);
    }
    triangles.push([remaining[0], remaining[1], remaining[2]]);
    triangles
}

/// Body half-thickness: the grips are deeper than the centre.
fn body_depth(z: f64) -> f64 {
    let t = ((z - 0.15) / 0.55).clamp(0.0, 1.0);
    0.15 + 0.13 * t * t * (3.0 - 2.0 * t)
}

/// A rounded body lofted through rings of the outline. The top stays flat
/// at [`TOP`] and the underside bulges deeper under the grips.
fn body(triangles: &mut Vec<Triangle>) {
    let outline = outline();
    let normals = vertex_normals(&outline);
    let rings = 9;
    let ring = |k: usize| -> Vec<Vec3> {
        // From the top cap (k = 0) round the side to the bottom cap.
        let angle = std::f64::consts::PI * (0.5 - k as f64 / (rings - 1) as f64);
        let inset = BEVEL * (1.0 - angle.cos());
        outline
            .iter()
            .zip(&normals)
            .map(|(&(x, z), &(nx, nz))| {
                let depth = body_depth(z);
                let centre = TOP - depth;
                [x - nx * inset, centre + depth * angle.sin(), z - nz * inset]
            })
            .collect()
    };
    let rings: Vec<_> = (0..rings).map(ring).collect();
    for pair in rings.windows(2) {
        let n = outline.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let quad = [pair[0][i], pair[0][j], pair[1][j], pair[1][i]];
            triangles.push(Triangle {
                points: [quad[0], quad[1], quad[2]],
                ink: BODY_INK,
            });
            triangles.push(Triangle {
                points: [quad[0], quad[2], quad[3]],
                ink: BODY_INK,
            });
        }
    }
    let flat: Vec<_> = rings[0].iter().map(|p| (p[0], p[2])).collect();
    for [a, b, c] in triangulate(&flat) {
        for cap in [&rings[0], rings.last().expect("rings")] {
            triangles.push(Triangle {
                points: [cap[a], cap[b], cap[c]],
                ink: BODY_INK,
            });
        }
    }
}

/// A closed convex prism from a top-view polygon between two heights.
fn prism(polygon: &[(f64, f64)], bottom: f64, top: f64, ink: f64, triangles: &mut Vec<Triangle>) {
    let at = |(x, z): (f64, f64), y| [x, y, z];
    for i in 1..polygon.len() - 1 {
        for y in [bottom, top] {
            triangles.push(Triangle {
                points: [at(polygon[0], y), at(polygon[i], y), at(polygon[i + 1], y)],
                ink,
            });
        }
    }
    for i in 0..polygon.len() {
        let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
        triangles.push(Triangle {
            points: [at(a, top), at(b, top), at(b, bottom)],
            ink,
        });
        triangles.push(Triangle {
            points: [at(a, top), at(b, bottom), at(a, bottom)],
            ink,
        });
    }
}

fn circle(center: (f64, f64), radius: f64, sides: usize) -> Vec<(f64, f64)> {
    (0..sides)
        .map(|i| {
            let angle = TAU * i as f64 / sides as f64;
            (
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        })
        .collect()
}

fn rectangle(x: (f64, f64), z: (f64, f64)) -> Vec<(f64, f64)> {
    vec![(x.0, z.0), (x.0, z.1), (x.1, z.1), (x.1, z.0)]
}

/// The controller model, built once.
pub fn controller() -> &'static [Triangle] {
    static MESH: OnceLock<Vec<Triangle>> = OnceLock::new();
    MESH.get_or_init(|| {
        let mut mesh = Vec::new();
        body(&mut mesh);
        let top = TOP;
        // Touchpad.
        prism(
            &rectangle((-0.3, 0.3), (-0.4, -0.06)),
            top - 0.01,
            top + 0.02,
            0.3,
            &mut mesh,
        );
        // Thumbsticks: a collar, a shaft and a wider cap.
        for x in [-0.36, 0.36] {
            prism(
                &circle((x, 0.18), 0.13, 20),
                top - 0.01,
                top + 0.03,
                0.4,
                &mut mesh,
            );
            prism(
                &circle((x, 0.18), 0.05, 12),
                top,
                top + 0.1,
                0.55,
                &mut mesh,
            );
            prism(
                &circle((x, 0.18), 0.09, 18),
                top + 0.1,
                top + 0.14,
                0.62,
                &mut mesh,
            );
        }
        for (dx, dz) in [(0.0, -0.1), (0.0, 0.1), (-0.1, 0.0), (0.1, 0.0)] {
            // Face buttons on the right, d-pad on the left.
            prism(
                &circle((0.7 + dx, -0.12 + dz), 0.045, 12),
                top - 0.01,
                top + 0.035,
                0.6,
                &mut mesh,
            );
            prism(
                &rectangle(
                    (-0.7 + dx - 0.04, -0.7 + dx + 0.04),
                    (-0.12 + dz - 0.04, -0.12 + dz + 0.04),
                ),
                top - 0.01,
                top + 0.03,
                0.6,
                &mut mesh,
            );
        }
        for x in [-0.62, 0.62] {
            // Shoulder buttons and the triggers below them on the far edge.
            prism(
                &rectangle((x - 0.18, x + 0.18), (-0.47, -0.3)),
                top - 0.06,
                top + 0.02,
                0.45,
                &mut mesh,
            );
            prism(
                &rectangle((x - 0.15, x + 0.15), (-0.5, -0.3)),
                -0.2,
                top - 0.08,
                0.5,
                &mut mesh,
            );
        }
        mesh
    })
}

/// Rasterises `triangles` with a depth test into a transparent image.
///
/// `project` maps a world point to image pixels and a depth that grows
/// toward the camera. `place` maps device coordinates to world coordinates.
/// The base shade mixes `bg` toward `fg` by each triangle's ink, darkened
/// where the surface faces away from `light`.
#[allow(clippy::too_many_arguments)]
pub fn rasterise(
    triangles: &[Triangle],
    width: i32,
    height: i32,
    place: impl Fn(Vec3) -> Vec3,
    project: impl Fn(Vec3) -> (f64, f64, f64),
    camera: Vec3,
    light: Vec3,
    [fg, bg]: [Vec3; 2],
) -> Option<cairo::ImageSurface> {
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, width, height).ok()?;
    let stride = usize::try_from(surface.stride()).ok()?;
    let (w, h) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    let mut depth = vec![f64::NEG_INFINITY; w * h];
    {
        let mut data = surface.data().ok()?;
        for triangle in triangles {
            let world = triangle.points.map(&place);
            let mut normal = unit(cross(sub(world[1], world[0]), sub(world[2], world[0])));
            if dot(normal, camera) < 0.0 {
                // Closed solids only show faces toward the camera, so light
                // each face from the side being seen.
                normal = normal.map(|v| -v);
            }
            let lit = dot(normal, light).max(0.0);
            let shade = triangle.ink + 0.34 * (1.0 - lit);
            let rgb: [u8; 3] = std::array::from_fn(|i| {
                ((bg[i] + (fg[i] - bg[i]) * shade).clamp(0.0, 1.0) * 255.0).round() as u8
            });
            let [a, b, c] = world.map(&project);
            let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            if area.abs() < 1e-9 {
                continue;
            }
            let min_x = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
            let max_x = a.0.max(b.0).max(c.0).ceil().min(width as f64 - 1.0);
            let min_y = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
            let max_y = a.1.max(b.1).max(c.1).ceil().min(height as f64 - 1.0);
            if max_x < 0.0 || max_y < 0.0 {
                continue;
            }
            for y in min_y..=max_y as usize {
                let py = y as f64 + 0.5;
                for x in min_x..=max_x as usize {
                    let px = x as f64 + 0.5;
                    let edge = |p: (f64, f64, f64), q: (f64, f64, f64)| {
                        ((q.0 - p.0) * (py - p.1) - (q.1 - p.1) * (px - p.0)) / area
                    };
                    let (wa, wb, wc) = (edge(b, c), edge(c, a), edge(a, b));
                    if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                        continue;
                    }
                    let z = wa * a.2 + wb * b.2 + wc * c.2;
                    let index = y * w + x;
                    if z <= depth[index] {
                        continue;
                    }
                    depth[index] = z;
                    let offset = y * stride + x * 4;
                    // Cairo's ARGB32 is native-endian premultiplied 0xAARRGGBB.
                    let pixel = u32::from_be_bytes([255, rgb[0], rgb[1], rgb[2]]);
                    data[offset..offset + 4].copy_from_slice(&pixel.to_ne_bytes());
                }
            }
        }
    }
    surface.mark_dirty();
    Some(surface)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ear_clipping_covers_the_concave_outline() {
        let outline = outline();
        let triangles = triangulate(&outline);
        assert_eq!(triangles.len(), outline.len() - 2);
        let area: f64 = triangles
            .iter()
            .map(|&[a, b, c]| signed_area(&[outline[a], outline[b], outline[c]]).abs())
            .sum();
        assert!((area - signed_area(&outline).abs()).abs() < 1e-9);
    }

    #[test]
    fn body_has_real_thickness_and_deeper_grips() {
        let mesh = controller();
        let ys = || mesh.iter().flat_map(|t| t.points).map(|p| p[1]);
        let top = ys().fold(f64::MIN, f64::max);
        let bottom = ys().fold(f64::MAX, f64::min);
        assert!(top - bottom > 0.5, "{top} {bottom}");
        assert!(body_depth(0.8) > body_depth(0.0) + 0.1);
    }
}
