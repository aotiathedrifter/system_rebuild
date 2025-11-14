use bevy_ecs::entity::Entity;
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use ogl33::{
    GL_ALWAYS, GL_DECR_WRAP, GL_DEPTH_TEST, GL_EQUAL, GL_FALSE, GL_INCR_WRAP, GL_KEEP, GL_LESS,
    GL_STENCIL_TEST, GL_TRUE, GLuint, glColorMask, glDepthFunc, glDisable, glEnable, glStencilFunc,
    glStencilOp,
};

use crate::{
    crystal::{AABB, Camera, ClipPlane, Quad, Ray, Transform, WeakFrustum},
    formation::Model,
    snow::{ShaderProgram, Texture},
};

pub type PortalDrawCallback<'a> =
    &'a dyn Fn(&Mat4, &Mat4, &Vec3, &ClipPlane, usize, &mut Vec<SceneDebugInfo>);
pub type ObjectDrawCallback<'a> = &'a dyn Fn(&Mat4, &Mat4, &Vec3, &ClipPlane, &Object);
pub type LightDrawCallback<'a> = &'a dyn Fn(&Vec3, &Light);

pub enum Material {
    Color(Vec3, String),
    Texture(Texture, String),
}

pub struct Object {
    pub transform: Transform,
    pub scale: Vec3, // TODO: Combine with Transform? As it is, that would imply either:
    //  - That portals can rescale space (nope)
    //  - That portal entrys may be a different size than their exits (technically this is already true)
    pub model: Model,
    pub materials: Vec<Material>,
    pub callback_id: usize, //: ObjectDrawCallback<'a>,
    pub visibile: bool,
    pub tangible: bool,
    pub entity: Option<Entity>,
}

#[derive(Clone)]
pub struct Light {
    pub position: Vec3,
    pub color: Vec3,
    pub strength: f32,
    pub radius: f32,
    pub callback_id: usize, //: LightDrawCallback<'a>,
    pub visible: bool,
}

pub struct Room {
    pub portals: Vec<Portal>,
    pub bounds: AABB,
    pub callback_id: usize,
    pub objects: Vec<usize>,
    pub lights: Vec<usize>,
    pub depth: i32,
}

pub struct World {
    pub rooms: Vec<Room>,
    pub objects: Vec<Object>,
    pub lights: Vec<Light>,
}

// Note that hit_point and hit_normal are local to the hit room's coordinate space
pub struct RaycastResult {
    pub hit_room: usize,
    pub hit_point: Vec3,
    pub hit_normal: Vec3,
    pub hit_object: usize,
    pub dist: f32,
}

pub enum DistTarget {
    Position(Vec3),
    Object(usize),
    ObjectOffset(usize, Vec3),
}

impl World {
    pub fn new() -> Self {
        Self {
            rooms: Vec::new(),
            lights: Vec::new(),
            objects: Vec::new(),
        }
    }

    pub fn cast_ray(
        &self,
        from_room: usize,
        ray: Ray,
        ignore_obj: Option<usize>,
        min_dist: f32,
    ) -> Option<RaycastResult> {
        let room = &self.rooms[from_room];
        let mut closest_model: Option<(f32, Vec3, usize)> = None;
        for obj_id in &room.objects {
            let obj = &self.objects[*obj_id];
            if !obj.tangible || ignore_obj.is_some_and(|ignore_obj| ignore_obj == *obj_id) {
                continue;
            }
            let hit = ray.vs_model(&obj.model, &obj.transform, obj.scale, min_dist);
            if let Some(hit) = hit {
                if hit.0 > min_dist && closest_model.is_none_or(|closest| hit.0 < closest.0) {
                    closest_model = Some((hit.0, hit.1, *obj_id));
                }
            }
        }
        let mut closest_portal: Option<(f32, Vec3, &Portal)> = None;
        for portal in &room.portals {
            let hit = ray.vs_quad(&portal.get_quad());
            if let Some(hit) = hit {
                if closest_portal.is_none_or(|closest| hit.0 < closest.0) {
                    closest_portal = Some((hit.0, hit.1, portal));
                }
            }
        }
        if closest_portal
            .is_some_and(|cportal| closest_model.is_none_or(|cmodel| cportal.0 < cmodel.0))
        {
            let portal = closest_portal.unwrap().2;
            let target_portal = &self.rooms[portal.target_room].portals[portal.target_portal];
            let new_ray_points = calc_portal_points(
                &[ray.origin, ray.origin + ray.direction],
                &portal.transform,
                &target_portal.transform,
            );
            let new_dir = (new_ray_points[1] - new_ray_points[0]).normalize();
            let recurse_result = self.cast_ray(
                portal.target_room,
                Ray::new(
                    new_ray_points[0] + new_dir * closest_portal.unwrap().0,
                    new_dir,
                )
                .unwrap(),
                None,
                min_dist,
            );
            if let Some(mut hit) = recurse_result {
                hit.dist += closest_portal.unwrap().0;
                return Some(hit);
            } else {
                return None;
            }
        } else if let Some(closest_model) = closest_model {
            return Some(RaycastResult {
                dist: closest_model.0,
                hit_normal: closest_model.1,
                hit_object: closest_model.2,
                hit_point: ray.origin + ray.direction * closest_model.0,
                hit_room: from_room,
            });
        } else {
            return None;
        }
    }

    pub fn get_closest(
        &self,
        target_a: DistTarget,
        room_a: usize,
        target_b: DistTarget,
        room_b: usize,
        needs_sight: bool,
        min_dist: f32,
    ) -> Option<(f32, Vec3)> {
        let mut closest = None;

        let pos_a = match target_a {
            DistTarget::Position(pos) => pos,
            DistTarget::Object(obj) => self.objects[obj].transform.position,
            DistTarget::ObjectOffset(obj, offset) => self.objects[obj].transform.position + offset,
        };
        let pos_b = match target_b {
            DistTarget::Position(pos) => pos,
            DistTarget::Object(obj) => self.objects[obj].transform.position,
            DistTarget::ObjectOffset(obj, offset) => self.objects[obj].transform.position + offset,
        };

        let object_a = match target_a {
            DistTarget::Position(_) => None,
            DistTarget::Object(obj) => Some(obj),
            DistTarget::ObjectOffset(obj, _offset) => Some(obj),
        };

        let object_b = match target_b {
            DistTarget::Position(_) => None,
            DistTarget::Object(obj) => Some(obj),
            DistTarget::ObjectOffset(obj, _offset) => Some(obj),
        };

        if room_a == room_b && pos_a == pos_b {
            return Some((0.0, Vec3::ZERO));
        }

        if room_a == room_b {
            let dist = pos_a.distance(pos_b);
            let sight = !needs_sight
                || self
                    .cast_ray(
                        room_a,
                        Ray::from_points(pos_a, pos_b).unwrap(),
                        object_a,
                        min_dist,
                    )
                    .is_none_or(|hit| {
                        hit.dist >= dist || object_b.is_none_or(|obj| hit.hit_object == obj)
                    });
            closest = if sight {
                Some((dist, (pos_b - pos_a) / dist))
            } else {
                None
            };
        }

        let room_a_def = &self.rooms[room_a];
        for portal in &room_a_def.portals {
            if portal.target_room == room_b {
                let pos_b_rel = calc_portal_points(
                    &[pos_b],
                    &self.rooms[room_b].portals[portal.target_portal].transform,
                    &portal.transform,
                )[0];

                // TODO: Clean up duplicate code
                let dist = pos_a.distance(pos_b_rel);
                let sight = !needs_sight
                    || self
                        .cast_ray(
                            room_a,
                            Ray::from_points(pos_a, pos_b_rel).unwrap(),
                            object_a,
                            min_dist,
                        )
                        .is_some_and(|hit| {
                            hit.dist >= dist || object_b.is_none_or(|obj| hit.hit_object == obj)
                        });
                closest = if sight && closest.is_none_or(|closest| closest.0 > dist) {
                    Some((dist, (pos_b_rel - pos_a) / dist))
                } else {
                    None
                };
            }
        }

        closest
    }

    pub fn add_room(&mut self, room: Room) -> usize {
        self.rooms.push(room);
        self.rooms.len() - 1
    }

    pub fn add_object(&mut self, object: Object) -> usize {
        self.objects.push(object);
        self.objects.len() - 1
    }

    pub fn add_light(&mut self, light: Light) -> usize {
        self.lights.push(light);
        self.lights.len() - 1
    }

    pub fn add_portals(
        &mut self,
        room_a: usize,
        transform_a: Transform,
        room_b: usize,
        transform_b: Transform,
        size: Vec2,
    ) -> (usize, usize) {
        let room_a_portal = self.rooms[room_a].portals.len();
        let room_b_portal = self.rooms[room_b].portals.len();
        self.rooms[room_a].portals.push(Portal {
            size,
            target_room: room_b,
            target_portal: room_b_portal,
            transform: transform_a,
        });
        self.rooms[room_b].portals.push(Portal {
            size,
            target_room: room_a,
            target_portal: room_a_portal,
            transform: transform_b,
        });
        (room_a_portal, room_b_portal)
    }
}

pub struct Portal {
    pub transform: Transform,
    pub size: Vec2,
    pub target_room: usize,
    pub target_portal: usize,
}

impl Portal {
    pub fn get_world_quad(transform: &Transform, size: Vec2) -> Quad {
        let quad_transform = Mat4::from_translation(transform.position)
            * Mat4::from_quat(transform.rotation)
            * Mat4::from_scale(Vec3::new(size.x / 2.0, 1.0, size.y / 2.0));
        let portal_quad: Vec<Vec3> = [
            Vec4::new(1.0, 0.0, 1.0, 1.0),
            Vec4::new(1.0, 0.0, -1.0, 1.0),
            Vec4::new(-1.0, 0.0, -1.0, 1.0),
            Vec4::new(-1.0, 0.0, 1.0, 1.0),
        ]
        .iter()
        .map(|point| {
            let transformed = quad_transform * point;
            Vec3::new(transformed.x, transformed.y, transformed.z) / transformed.w
        })
        .collect();

        Quad([
            portal_quad[0],
            portal_quad[1],
            portal_quad[2],
            portal_quad[3],
        ])
    }

    pub fn get_quad(&self) -> Quad {
        Self::get_world_quad(&self.transform, self.size)
    }
}

pub struct DrawStep<'a> {
    pub step_render: usize,
    pub portal_transform_look_in: Option<&'a Transform>,
    pub portal_scale: Vec3,
    pub camera: Camera,
    pub world_shift: Vec3,
    pub next_steps: Vec<usize>,
    pub clip_plane: ClipPlane,
    pub room_id: usize,
}

pub fn calc_portals(cube: &Transform, portal_in: &Transform, portal_out: &Transform) -> Transform {
    let inv_rot = portal_in.rotation.inverse();
    let flip = Quat::from_rotation_z(std::f32::consts::PI);

    let rel_pos = inv_rot.mul_vec3(cube.position - portal_in.position);

    Transform {
        position: portal_out.position + (portal_out.rotation * flip).mul_vec3(rel_pos),
        rotation: (portal_out.rotation * flip) * inv_rot * cube.rotation,
    }
}

pub fn calc_portal_points(
    points: &[Vec3],
    portal_in: &Transform,
    portal_out: &Transform,
) -> Vec<Vec3> {
    let inv_rot = portal_in.rotation.inverse();
    let flip = Quat::from_rotation_z(std::f32::consts::PI);

    let mut result = Vec::with_capacity(points.len());
    for point in points {
        let rel_pos = inv_rot.mul_vec3(point - portal_in.position);
        result.push(portal_out.position + (portal_out.rotation * flip).mul_vec3(rel_pos));
    }
    result
}

pub struct PortalDebugInfo {
    pub camera_pos: Vec3,
    pub camera_view: Vec3,
    pub portal_in_transform: Transform,
    pub portal_in_size: Vec2,
    pub portal_out_transform: Transform,
    pub frustum: WeakFrustum,
}

pub struct SceneDebugInfo {
    pub room_origin: Vec3,
}

pub fn build_portal_draw_steps<'a>(
    camera: &'a Camera,
    rooms: &'a Vec<Room>,
    current_room: usize,
    max_depth: i32,
    portal_debugs: &'a mut Vec<PortalDebugInfo>,
) -> Vec<DrawStep<'a>> {
    let mut draw_steps: Vec<DrawStep> = Vec::new();

    let room = &rooms[current_room];

    let next_portals =
        get_visible_portals(&[&camera.get_frustum()], room, Vec3::ZERO, camera.position);
    // TODO: Base world shifts on room.bounds.min instead of the room origin
    let mut world_shift_count = 0; // TODO: Rename to something that makes sense, as this is use for things other than world shift now
    let mut world_shift_accum = Vec3::ZERO;
    // TODO: Take light radii into account
    let room_size = room.bounds.max - room.bounds.min;
    world_shift_accum += Vec3::X * room_size.x / 2.0;
    let mut room_widest = room_size.z;
    let portal_depth = 0;

    let mut next_draw_steps = Vec::new();
    let mut next_steps = Vec::new();
    for portal in next_portals {
        next_steps.push(world_shift_count as usize + 1);
        let (mut new_portal_debugs, mut new_draw_steps) = build_portal_draw_steps_recurse(
            &portal,
            portal_depth + 1,
            rooms,
            Vec3::ZERO,
            &mut world_shift_count,
            &mut world_shift_accum,
            &mut room_widest,
            &camera,
            max_depth,
        );
        portal_debugs.append(&mut new_portal_debugs);
        next_draw_steps.append(&mut new_draw_steps);
    }

    draw_steps.push(DrawStep {
        step_render: room.callback_id,
        portal_transform_look_in: None,
        portal_scale: Vec3::ZERO,
        camera: camera.clone(),
        world_shift: Vec3::ZERO,
        next_steps,
        clip_plane: ClipPlane {
            position: Vec3::new(0.0, -100.0, 0.0),
            normal: Vec3::Y,
        },
        room_id: current_room,
    });
    draw_steps.append(&mut next_draw_steps);

    draw_steps
}

fn build_portal_draw_steps_recurse<'a, 'b, 'c>(
    portal: &'a Portal,
    portal_depth: i32,
    rooms: &'a Vec<Room>,
    world_shift: Vec3,
    world_shift_count: &mut u32,
    world_shift_accum: &mut Vec3,
    room_widest: &mut f32,
    camera: &Camera,
    max_depth: i32,
) -> (Vec<PortalDebugInfo>, Vec<DrawStep<'a>>)
where
    'a: 'b,
    'a: 'c,
{
    let target_portal = &rooms[portal.target_room].portals[portal.target_portal];
    let portal_exit_transform = &target_portal.transform;

    let room = &rooms[portal.target_room];
    // TODO: Take light radii into account (removes need for margin)
    let room_size = room.bounds.max - room.bounds.min;
    *room_widest = room_size.z.max(*room_widest);
    *world_shift_accum += Vec3::X * room_size.x / 2.0;
    *world_shift_accum += Vec3::X * 5.0; // Margin between rooms.

    *world_shift_count += 1;
    // TODO: Make world shift dynamic based on room size
    let next_world_shift = *world_shift_accum;

    *world_shift_accum += Vec3::X * room_size.x / 2.0;

    let next_in = Transform {
        position: portal.transform.position + world_shift,
        rotation: portal.transform.rotation,
    };
    let next_out = Transform {
        position: portal_exit_transform.position + next_world_shift,
        rotation: portal_exit_transform.rotation,
    };

    let cam_points = calc_portal_points(
        &[
            camera.position,
            camera.position + camera.view,
            camera.position + camera.up,
        ],
        &next_in,
        &next_out,
    );

    let camera = Camera {
        position: cam_points[0],
        view: cam_points[1] - cam_points[0],
        up: cam_points[2] - cam_points[0],
        ..camera.clone()
    };

    let frustum = WeakFrustum::from_window(
        Portal::get_world_quad(&next_out, portal.size),
        camera.position,
    );
    // TODO: Clip frustum based on previous frustums in portal tree

    let mut portal_debugs = Vec::new();
    if let Some(frustum) = &frustum {
        portal_debugs.push(PortalDebugInfo {
            camera_pos: camera.position,
            camera_view: camera.view,
            portal_in_transform: next_in.clone(),
            portal_in_size: portal.size,
            portal_out_transform: next_out.clone(),
            frustum: frustum.clone(),
        });
    }

    let mut draw_steps = Vec::new();
    if let Some(frustum) = frustum {
        let next_portals = get_visible_portals(
            &[&frustum, &camera.get_frustum()],
            room,
            next_world_shift,
            camera.position,
        );

        let mut next_steps = Vec::new();
        let mut next_draw_steps = Vec::new();
        if portal_depth < max_depth {
            for portal in next_portals {
                next_steps.push(*world_shift_count as usize + 1);
                let (mut new_portal_debugs, mut new_draw_steps) = build_portal_draw_steps_recurse(
                    &portal,
                    portal_depth + 1,
                    rooms,
                    next_world_shift,
                    world_shift_count,
                    world_shift_accum,
                    room_widest,
                    &camera,
                    max_depth,
                );
                // TODO: I'd prefer to only build the vectors once, but I'm not sure how to do that yet while obeying Rust's lifetime rules
                portal_debugs.append(&mut new_portal_debugs);
                next_draw_steps.append(&mut new_draw_steps);
            }
        }

        draw_steps.push(DrawStep {
            step_render: room.callback_id,
            portal_transform_look_in: Some(&portal.transform),
            portal_scale: Vec3::new(portal.size.x / 2.0, 1.0, portal.size.y / 2.0),
            camera: camera.clone(),
            world_shift: next_world_shift,
            next_steps,
            clip_plane: ClipPlane {
                position: portal_exit_transform.position + next_world_shift,
                normal: portal_exit_transform.rotation.mul_vec3(Vec3::Y),
            },
            room_id: portal.target_room,
        });
        draw_steps.append(&mut next_draw_steps);
    }
    (portal_debugs, draw_steps)
}

fn get_visible_portals<'a>(
    frustums: &[&WeakFrustum],
    room: &'a Room,
    world_shift: Vec3,
    viewpoint: Vec3,
) -> Vec<&'a Portal> {
    let mut portals: Vec<&'a Portal> = Vec::new();
    for portal in &room.portals {
        let portal_transform = Transform {
            position: portal.transform.position + world_shift,
            rotation: portal.transform.rotation,
        };
        let portal_quad = Portal::get_world_quad(&portal_transform, portal.size);
        if portal_quad.is_in_front(viewpoint) {
            let mut all_visible = true;
            for frustum in frustums {
                all_visible &= frustum.is_quad_visible(&portal_quad);
            }
            if all_visible {
                portals.push(&portal);
            }
        }
    }
    portals
}

pub fn render_portals(
    camera: &Camera,
    draw_steps: &Vec<DrawStep>,
    unlit_program: &ShaderProgram,
    portal_pushback_program: &ShaderProgram,
    portal_draw_callbacks: &Vec<PortalDrawCallback>,
    mut scene_debugs: &mut Vec<SceneDebugInfo>,
    portal_model: &Model,
) {
    let portal_depth = 0;

    unsafe {
        glEnable(GL_STENCIL_TEST);
    }

    let projection = camera.get_projection();

    render_portal_step(
        &projection,
        unlit_program,
        portal_pushback_program,
        &draw_steps,
        0,
        portal_draw_callbacks,
        portal_depth,
        &mut scene_debugs,
        portal_model,
    );

    unsafe {
        glDisable(GL_STENCIL_TEST);
    }
}

fn render_portal_step(
    projection: &Mat4,
    unlit_program: &ShaderProgram,
    portal_pushback_program: &ShaderProgram,
    draw_steps: &Vec<DrawStep>,
    draw_step: usize,
    portal_draw_callbacks: &Vec<PortalDrawCallback>,
    portal_depth: i32,
    mut scene_debugs: &mut Vec<SceneDebugInfo>,
    portal_model: &Model,
) {
    unsafe {
        glStencilFunc(GL_EQUAL, portal_depth, 0xFF);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
    }

    let current_draw_step = &draw_steps[draw_step];

    // General transforms
    let view = current_draw_step.camera.get_view();

    let clip_plane = &current_draw_step.clip_plane;

    let world_shift = current_draw_step.world_shift;

    (portal_draw_callbacks[current_draw_step.step_render])(
        &view,
        &projection,
        &world_shift,
        &clip_plane,
        current_draw_step.room_id,
        scene_debugs,
    );

    for next_step in current_draw_step.next_steps.iter() {
        let next_step_info = &draw_steps[*next_step];
        let portal_entry_transform = next_step_info.portal_transform_look_in.as_ref().unwrap(); // Exiting this room, entering the next

        // Enable stencil test: pass if equal to portal depth, increment on all pass; draw portal
        unsafe {
            glStencilOp(GL_KEEP, GL_KEEP, GL_INCR_WRAP);
        }

        let world_shift_mat = Mat4::from_translation(world_shift);

        unlit_program.use_program();
        let transform = world_shift_mat
            * Mat4::from_translation(portal_entry_transform.position)
            * Mat4::from_quat(portal_entry_transform.rotation)
            * Mat4::from_scale(next_step_info.portal_scale);
        unlit_program.set_mat4("view_mat", &view);
        unlit_program.set_mat4("projection", &projection);
        unlit_program.set_mat4("transform", &transform);

        portal_model.bind_and_draw();

        // Set stencil check equal to portal depth
        unsafe {
            glStencilFunc(GL_EQUAL, portal_depth + 1, 0xFF);
            glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        }

        // Set depth func to always pass; draw portal, push fragment depth back
        unsafe {
            glDepthFunc(GL_ALWAYS);
        }
        portal_pushback_program.use_program();
        portal_pushback_program.set_mat4("view_mat", &view);
        portal_pushback_program.set_mat4("projection", &projection);
        portal_pushback_program.set_mat4("transform", &transform);
        portal_pushback_program.set_vec3("clearColor", &Vec3::ZERO);
        portal_model.draw();

        // Reset depth func
        unsafe {
            glDepthFunc(GL_LESS);
        }

        /*
        If not at max depth: for each visible portal in room:
            move camera relative to portal; recurse to Loop
            Set portal depth back to this portal's depth
            Set stencil check to pass if greater or equal to portal depth; set to portal depth on pass; draw portal
        */

        render_portal_step(
            projection,
            unlit_program,
            portal_pushback_program,
            draw_steps,
            *next_step,
            portal_draw_callbacks,
            portal_depth + 1,
            &mut scene_debugs,
            portal_model,
        );

        // Pop stencil off (decrement) when done descending (Alt option: overwrite before descending again?)
        unsafe {
            glStencilOp(GL_KEEP, GL_KEEP, GL_DECR_WRAP);
            glColorMask(GL_FALSE, GL_FALSE, GL_FALSE, GL_FALSE);
        }

        unlit_program.use_program();
        unlit_program.set_mat4("view_mat", &view);
        unlit_program.set_mat4("projection", &projection);
        unlit_program.set_mat4("transform", &transform);

        portal_model.bind_and_draw();

        unsafe {
            glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
            glStencilFunc(GL_EQUAL, portal_depth, 0xFF);
            glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        }
    }
}
