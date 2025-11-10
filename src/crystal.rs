use glam::{Mat4, Quat, Vec3};

use crate::formation::Model;

#[derive(Clone)]
pub struct AABB {
    pub min: Vec3,
    pub max: Vec3,
}

impl AABB {
    pub fn new(a: Vec3, b: Vec3) -> Self {
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }
}

// Assumes all points are coplanar
// TODO: Enforce this assumption
pub struct Quad(pub [Vec3; 4]);

impl Quad {
    pub fn is_in_front(&self, point: Vec3) -> bool {
        let to_point = (point - self.0[1]).normalize();
        to_point.dot(self.get_normal()) > 0.0
    }

    pub fn get_normal(&self) -> Vec3 {
        let side_a = (self.0[0] - self.0[1]).normalize();
        let side_b = (self.0[2] - self.0[1]).normalize();
        side_b.cross(side_a)
    }
}

#[derive(Clone)]
pub struct Camera {
    pub position: Vec3,
    pub view: Vec3,
    pub up: Vec3,
    pub aspect_ratio: f32,
    pub fov: f32,
    pub near: f32,
    pub far: f32,
}

impl Camera {
    pub fn get_frustum(&self) -> WeakFrustum {
        let camera_right = self.view.cross(self.up);

        let fov_left =
            (self.view - camera_right * self.aspect_ratio * (self.fov / 2.0).tan()).normalize();
        let fov_left_norm = fov_left.cross(self.up);

        let fov_right =
            (self.view + camera_right * self.aspect_ratio * (self.fov / 2.0).tan()).normalize();
        let fov_right_norm = self.up.cross(fov_right);

        let fov_up = (self.view + self.up * (self.fov / 2.0).tan()).normalize();
        let fov_up_norm = fov_up.cross(camera_right);

        let fov_down = (self.view - self.up * (self.fov / 2.0).tan()).normalize();
        let fov_down_norm = camera_right.cross(fov_down);

        WeakFrustum {
            planes: [
                Plane::from_position(fov_left_norm, fov_left + self.position).unwrap(),
                Plane::from_position(fov_right_norm, fov_right + self.position).unwrap(),
                Plane::from_position(fov_up_norm, fov_up + self.position).unwrap(),
                Plane::from_position(fov_down_norm, fov_down + self.position).unwrap(),
                Plane::from_position(self.view, self.position).unwrap(),
            ],
        }
    }

    pub fn get_projection(&self) -> Mat4 {
        Mat4::perspective_rh_gl(self.fov, self.aspect_ratio, self.near, self.far)
    }

    pub fn get_view(&self) -> Mat4 {
        Mat4::look_at_rh(
            self.position,
            self.position + self.view.clone().normalize(),
            self.up,
        )
    }
}

// TODO: Replace with Plane
#[derive(Clone)]
pub struct ClipPlane {
    pub position: Vec3,
    pub normal: Vec3,
}

#[derive(Clone)]
pub struct WeakFrustum {
    pub planes: [Plane; 5],
}

impl WeakFrustum {
    pub fn from_window(quad: Quad, viewpoint: Vec3) -> Option<Self> {
        let mut planes = Vec::new();
        let quad = &quad.0;
        for (i, point) in quad.iter().enumerate() {
            let next_point = quad[(i + 1) % quad.len()];
            let to_next_point = match (next_point - *point).try_normalize() {
                Some(normal) => normal,
                None => return None,
            };
            let view_norm = match (point - viewpoint).try_normalize() {
                Some(normal) => normal,
                None => return None,
            };
            match Plane::from_position(view_norm.cross(to_next_point), *point) {
                Some(plane) => planes.push(plane),
                None => return None,
            };
        }
        let side_a = (quad[0] - quad[1]).normalize();
        let side_b = (quad[2] - quad[1]).normalize();
        let quad_normal = side_b.cross(side_a);
        Some(Self {
            planes: [
                planes[0].clone(),
                planes[1].clone(),
                planes[2].clone(),
                planes[3].clone(),
                Plane::from_position(quad_normal, quad[0] + quad_normal * f32::EPSILON).unwrap(),
            ],
        })
    }

    pub fn is_quad_visible(&self, quad: &Quad) -> bool {
        let quad = &quad.0;
        let mut tris = vec![[quad[0], quad[1], quad[2]], [quad[2], quad[3], quad[0]]];
        for plane in &self.planes {
            let mut new_tris = Vec::new();
            for tri in tris {
                match plane.vs_triangle(&tri) {
                    TriangleClipResult::None => {}
                    TriangleClipResult::Single(tri) => new_tris.push(tri),
                    TriangleClipResult::Pair(pair) => {
                        new_tris.push(pair[0]);
                        new_tris.push(pair[1]);
                    }
                }
            }
            if new_tris.len() == 0 {
                return false;
            } else {
                tris = new_tris;
            }
        }
        true
    }
}

#[derive(Clone)]
pub struct Plane {
    pub normal: Vec3,
    pub dist: f32,
    pub origin: Vec3,
}

pub enum TriangleClipResult {
    None,
    Single([Vec3; 3]),
    Pair([[Vec3; 3]; 2]),
}

impl Plane {
    pub fn new(normal: Vec3, dist: f32) -> Option<Self> {
        normal.clone().try_normalize().and_then(|normal| {
            Some(Self {
                normal,
                dist,
                origin: normal * dist,
            })
        })
    }

    pub fn from_position(normal: Vec3, position: Vec3) -> Option<Self> {
        normal.clone().try_normalize().and_then(|normal| {
            Some(Self {
                normal,
                dist: position.dot(normal),
                origin: position,
            })
        })
    }

    pub fn vs_triangle(&self, triangle: &[Vec3; 3]) -> TriangleClipResult {
        // TODO: This is massive overkill, I think. Try deriving a plane from the triangle, getting plane vs plane line, and use that to split the triangle?
        // Also, profile to check if that's actually faster.
        let lines = [
            [triangle[0], triangle[1]],
            [triangle[1], triangle[2]],
            [triangle[2], triangle[0]],
        ];
        let mut new_points: Vec<Vec3> = Vec::new();
        let push_points = |point_a: Vec3, point_b: Vec3, new_points: &mut Vec<Vec3>| {
            if new_points.len() == 0
                || (new_points[new_points.len() - 1] - point_a).length_squared() > 0.00001
            {
                new_points.push(point_a);
            }
            if (new_points[0] - point_b).length_squared() > 0.00001 {
                new_points.push(point_b);
            }
        };
        let plane_org = self.normal * self.dist;
        for line in lines {
            let a = (line[0] - plane_org).normalize().dot(self.normal);
            let b = (line[1] - plane_org).normalize().dot(self.normal);
            if a > 0.0 && b > 0.0 {
                // Both points above plane, no change
                push_points(line[0], line[1], &mut new_points);
            } else if a > 0.0 && b <= 0.0 {
                // A is above, B is below. Raycast from A to B
                let ray = match Ray::from_points(line[0], line[1]) {
                    Some(ray) => ray,
                    None => return TriangleClipResult::None, // A to B is too small. Not a triangle (probably)
                };
                let t = match ray.vs_plane(&self) {
                    Some(t) => t,
                    None => return TriangleClipResult::None, // I'm not sure how this could happen, given A is above and B is below. Not a triangle (probably)
                };
                push_points(line[0], line[0] + ray.direction * t, &mut new_points);
            } else if a <= 0.0 && b > 0.0 {
                // B is above, A is below. Raycast from B to A
                let ray = match Ray::from_points(line[1], line[0]) {
                    Some(ray) => ray,
                    None => return TriangleClipResult::None, // A to B is too small. Not a triangle (probably)
                };
                let t = match ray.vs_plane(&self) {
                    Some(t) => t,
                    None => return TriangleClipResult::None, // I'm not sure how this could happen, given B is above and A is below. Not a triangle (probably)
                };
                push_points(line[1] + ray.direction * t, line[1], &mut new_points);
            } // Otherwise both are below, don't push (other segments may create triangle)
        }
        if new_points.len() == 4 {
            TriangleClipResult::Pair([
                [new_points[0], new_points[1], new_points[2]],
                [new_points[2], new_points[3], new_points[0]],
            ])
        } else if new_points.len() == 3 {
            TriangleClipResult::Single([new_points[0], new_points[1], new_points[2]])
        } else {
            TriangleClipResult::None
        }
    }
}

pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, direction: Vec3) -> Option<Self> {
        match direction.clone().try_normalize() {
            Some(direction) => Some(Self { direction, origin }),
            None => None,
        }
    }

    pub fn from_points(origin: Vec3, target: Vec3) -> Option<Self> {
        Self::new(origin, target - origin)
    }

    pub fn vs_plane(&self, plane: &Plane) -> Option<f32> {
        let normal_dot = self.direction.dot(plane.normal);
        let origin_dot = self.origin.dot(plane.normal);
        if normal_dot < 0.0 {
            let t = (plane.dist - origin_dot) / normal_dot;
            if t >= 0.0 { Some(t) } else { None }
        } else {
            None
        }
    }

    pub fn vs_quad(&self, quad: &Quad) -> Option<(f32, Vec3)> {
        // Assumes quad is rectangular with no 0-length sides
        let side_a = (quad.0[0] - quad.0[1]).normalize();
        let side_b = (quad.0[2] - quad.0[1]).normalize();
        let quad_normal = side_b.cross(side_a);
        let hit = match Plane::from_position(quad_normal, quad.0[1]).and_then(|p| self.vs_plane(&p))
        {
            Some(hit) => hit,
            None => return None,
        };
        let hit_point = self.origin + self.direction * hit;
        for i in 0..quad.0.len() {
            let bound_check = (quad.0[i] - quad.0[(i + 1) % quad.0.len()]).normalize();
            let to_hit = match (hit_point - quad.0[i]).try_normalize() {
                Some(to_hit) => to_hit,
                None => return None,
            };
            if to_hit.dot(bound_check) > 0.0 {
                return None;
            }
        }
        Some((hit, quad_normal))
    }

    pub fn vs_triangle(&self, triangle: &[Vec3; 3]) -> Option<(f32, Vec3)> {
        // https://en.wikipedia.org/wiki/M%C3%B6ller%E2%80%93Trumbore_intersection_algorithm
        let side_a = triangle[1] - triangle[0];
        let side_b = triangle[2] - triangle[0];
        let ray_cross = self.direction.cross(side_b);
        let det = side_a.dot(ray_cross);
        if det < f32::EPSILON && det > -f32::EPSILON {
            return None;
        }
        let inv_det = 1.0 / det;
        let to_org = self.origin - triangle[0];
        let u = inv_det * to_org.dot(ray_cross);
        // TODO: Include epsilon?
        if u < 0.0 || u > 1.0 {
            return None;
        }

        let to_org_cross = to_org.cross(side_a);
        let v = inv_det * self.direction.dot(to_org_cross);
        // TODO: Include epsilon?
        if v < 0.0 || u + v > 1.0 {
            return None;
        }

        let t = inv_det * side_b.dot(to_org_cross);
        if t <= f32::EPSILON {
            None
        } else {
            Some((t, (side_a.cross(side_b)).normalize()))
        }
    }

    pub fn vs_model(
        &self,
        model: &Model,
        model_transform: &Transform,
        model_scale: Vec3,
        min_dist: f32,
    ) -> Option<(f32, Vec3)> {
        let inv_scale = 1.0 / model_scale;
        let effective_origin = self.origin - model_transform.position;
        let inv_rot = model_transform.rotation.inverse();
        let effective_dir = inv_rot.mul_vec3(self.direction);
        let transformed = Self::new(
            inv_scale * inv_rot.mul_vec3(effective_origin),
            effective_dir,
        )
        .unwrap();
        let mesh = match &model.mesh {
            Some(mesh) => mesh,
            None => return None,
        };
        let mut nearest: Option<(f32, Vec3)> = None;
        for triangle in mesh {
            if let Some(hit) = transformed.vs_triangle(&triangle) {
                // TODO: The normal may not correctly account for non-uniform scale. This may be as simple as the `(hit.1 * model_scale).normalize()`. Need to test.
                let hit = (
                    ((effective_dir * hit.0) * model_scale).length(),
                    (model_transform.rotation.mul_vec3(hit.1) * model_scale).normalize(),
                );
                if hit.0 > min_dist && nearest.is_none_or(|nearest| hit.0 < nearest.0) {
                    nearest = Some(hit);
                }
            }
        }
        nearest
    }
}

#[derive(Clone)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
}
