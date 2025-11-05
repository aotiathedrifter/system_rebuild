extern crate glfw;

mod control;
mod crystal;
mod formation;
mod hunter;
mod nova;
mod room_loader;
mod snow;

use core::f32;
use std::{
    collections::HashMap,
    f32::consts::PI,
    fs::{self, File},
};

use bevy_ecs::{component::Component, schedule::Schedule, system::Query, world::World};
use control::{ActionMap, InputAction};
use crystal::{AABB, Camera, ClipPlane, Plane, Ray, Transform};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use glfw::{Action, Context};
use hunter::AssetLoader;
use image::{DynamicImage, imageops};
use nova::{
    Light, LightDrawCallback, Material, Object, ObjectDrawCallback, Portal, Room, SceneDebugInfo,
    build_portal_draw_steps, calc_portals, render_portals,
};
use ogl33::{
    GL_BLEND, GL_CULL_FACE, GL_DEPTH_TEST, GL_DST_ALPHA, GL_EQUAL, GL_FILL, GL_FRONT_AND_BACK,
    GL_FUNC_ADD, GL_KEEP, GL_LINE, GL_MAX, GL_MULTISAMPLE, GL_ONE, GL_SRC_ALPHA, GL_STENCIL_TEST,
    GLint, glBlendEquationSeparate, glBlendFuncSeparate, glDisable, glEnable, glLineWidth,
    glPolygonMode, glStencilFunc, glStencilOp,
};
use rand::{Rng, rng};
use room_loader::RoomPrefab;
use snow::VAO;
use yaml_rust::YamlLoader;

const MOVE_SPEED: f32 = 8.0;
const LOOK_Y_SENS: f32 = 0.16;
const LOOK_X_SENS: f32 = 0.16;

const MESSAGE_RELEASE: &str = "System Failure (2025) - (Right click to release)";
const MESSAGE_FOCUS: &str = "System Failure (2025) - (Left click to focus)";

const WORLD_LIGHT: Vec3 = Vec3::ZERO; // Vec3::new(0.3, 0.1, 0.3);

// TODO: Integrate:
// https://crates.io/crates/mlua
// https://crates.io/crates/imgui or https://crates.io/crates/egui
// https://crates.io/crates/gstreamer-gl
// Maybe https://crates.io/crates/wgpu

fn spawn_room<'a>(
    room_def: &RoomPrefab<'a>,
    phys_world: &mut nova::World<'a>,
    draw_callback: ObjectDrawCallback<'a>,
    light_callback: LightDrawCallback<'a>,
) -> usize {
    let mut objects = Vec::new();

    objects.push(phys_world.add_object(Object {
        transform: Transform {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        },
        scale: Vec3::ONE,
        model: &room_def.model,
        materials: vec![
            Material::Color(Vec3::ONE, "objColor".to_string()),
            Material::Color(Vec3::ZERO, "emitColor".to_string()),
            //Material::Texture(&texture3, "albedoTexture".to_string()),
        ],
        callback: draw_callback,
        visibile: true,
    }));

    let mut rng = rng();

    let mut get_rand = |prop: &Option<&room_loader::EntityProp>| match prop {
        Some(prop) => match prop {
            room_loader::EntityProp::Scalar(val) => Some(*val),
            room_loader::EntityProp::Range(range) => Some(rng.random_range(range.0..range.1)),
            _ => None,
        },
        None => None,
    };

    let mut lights = Vec::new();
    const LIGHT_STRENGTH_MULT: f32 = 2.0;
    const LIGHT_RADIUS_MULT: f32 = 1.5;
    for entity in &room_def.entities {
        match entity.entity_type.as_str() {
            "light" => {
                let radius = get_rand(&entity.properties.get("radius")).unwrap_or(1.0);
                let strength = get_rand(&entity.properties.get("strength")).unwrap_or(1.0);
                let red = get_rand(&entity.properties.get("red")).unwrap_or(1.0);
                let green = get_rand(&entity.properties.get("green")).unwrap_or(1.0);
                let blue = get_rand(&entity.properties.get("blue")).unwrap_or(1.0);
                lights.push(phys_world.add_light(Light {
                    position: entity.position,
                    callback: light_callback,
                    color: Vec3::new(red, green, blue),
                    radius: radius * LIGHT_RADIUS_MULT,
                    strength: strength * LIGHT_STRENGTH_MULT,
                }));
            }
            _ => {}
        }
    }

    phys_world.add_room(Room {
        callback_id: 0,
        bounds: AABB::new(Vec3::splat(-1.0), Vec3::splat(1.0)),
        objects,
        lights,
        portals: Vec::new(),
    })
}

fn main() {
    // Load config

    let config = &YamlLoader::load_from_str(
        fs::read_to_string("assets/config.yaml")
            .expect("Couldn't read 'assets/config.yaml'")
            .as_str(),
    )
    .expect("Failed to load config: ")[0];

    let mut asset_loader = AssetLoader::new(&config["paths"]).expect("Couldn't start asset loader");

    let mut window_width = config["window"]["width"].as_i64().unwrap_or(512) as i32;
    let mut window_height = config["window"]["height"].as_i64().unwrap_or(512) as i32;

    let use_msaa = config["graphics"]["msaa"].as_bool().unwrap_or(true);
    let anisotropic_level = config["graphics"]["anisotropic_level"]
        .as_f64()
        .unwrap_or(8.0) as f32;
    let use_vsync = config["graphics"]["vsync"].as_bool().unwrap_or(true);
    let use_bloom = config["graphics"]["bloom"].as_bool().unwrap_or(true);

    let volume = config["audio"]["volume"].as_f64().unwrap_or(1.0) as f32;

    let action_map = ActionMap::new(&config["keyconfig"]).unwrap();

    // Set up window

    use glfw::fail_on_errors;
    let mut glfw = glfw::init(fail_on_errors!()).unwrap();

    glfw.window_hint(glfw::WindowHint::ContextVersionMajor(3));
    glfw.window_hint(glfw::WindowHint::ContextVersionMinor(3));
    glfw.window_hint(glfw::WindowHint::OpenGlProfile(
        glfw::OpenGlProfileHint::Core,
    ));
    glfw.window_hint(glfw::WindowHint::Samples(Some(4)));

    let (mut window, events) = glfw
        .create_window(
            window_width.try_into().unwrap(),
            window_height.try_into().unwrap(),
            MESSAGE_FOCUS,
            glfw::WindowMode::Windowed,
        )
        .expect("Failed to create GLFW window.");

    window.make_current();
    window.set_key_polling(true);
    window.set_mouse_button_polling(true);
    window.set_cursor_pos_polling(true);
    window.set_framebuffer_size_polling(true);

    if let DynamicImage::ImageRgba8(icon) = image::open("assets/textures/icon.png").unwrap() {
        window.set_icon(vec![
            imageops::resize(&icon, 16, 16, image::imageops::Lanczos3),
            imageops::resize(&icon, 32, 32, image::imageops::Lanczos3),
            imageops::resize(&icon, 48, 48, image::imageops::Lanczos3),
        ]);
    }

    if config["focus_on_start"].as_bool().unwrap_or(true) {
        window.focus();
    }

    if use_vsync {
        glfw.set_swap_interval(glfw::SwapInterval::Sync(1));
    }

    snow::load_opengl_functions(&mut window);

    snow::set_viewport(0, 0, window_width, window_height);

    snow::set_clear_color(Vec3::ZERO); //WORLD_LIGHT);

    let cube = formation::Model::gen_cube(true).expect("Could not generate cube");
    let ghost_cube = formation::Model::gen_cube(false).expect("Could not generate cube");
    let plane = formation::Model::gen_plane(true).expect("Could not generate plane");
    let unit_line = formation::Model::gen_line().expect("Could not generate line");

    // Load model
    let models = asset_loader
        .load_models(&config["models"])
        .expect("Could not load models");

    let model = &models["shadow"];
    let model2 = &models["lab_001"];
    let model3 = &models["mansion_001"];

    let room_list: Vec<String> = config["rooms"]
        .as_vec()
        .expect("Room list is not formatted correctly")
        .iter()
        .filter(|r| r.as_str().is_some())
        .map(|r| r.as_str().unwrap().to_owned())
        .collect();
    let initial_room = config["initial_room"]
        .as_str()
        .expect("Initial room not formatted correctly");

    let mut room_map = HashMap::new();

    for room in room_list {
        match RoomPrefab::from_file(&format!("assets/rooms/{}.yaml", room), &models) {
            Ok(room_prefab) => {
                room_map.entry(room).insert_entry(room_prefab);
            }
            Err(e) => println!("Could not load room: {}", e),
        }
    }

    unsafe {
        glEnable(GL_CULL_FACE);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_MULTISAMPLE);
        glLineWidth(2.0);
    }

    // Load texture

    let textures = asset_loader
        .load_textures(&config["textures"], anisotropic_level)
        .expect("Could not load textures");

    let texture2 = &textures["Skysoul"];
    let texture3 = &textures["Noise"];
    let white_pixel_texture = &textures["Pixel"];

    // Create framebuffers

    let gbuffer_layers = 4;

    // Effects framebuffers
    let mut effects_fbo_a =
        snow::Framebuffer::new(window_width, window_height, 1, false, true, false, true)
            .expect("Couldn't create framebuffer");
    let mut effects_fbo_b =
        snow::Framebuffer::new(window_width, window_height, 1, false, true, false, true)
            .expect("Couldn't create framebuffer");
    let mut effects_fbo_c =
        snow::Framebuffer::new(window_width, window_height, 1, false, true, false, true)
            .expect("Couldn't create framebuffer");

    // GBuffer
    let mut fbo = snow::Framebuffer::new(
        window_width,
        window_height,
        gbuffer_layers,
        false,
        true,
        true,
        true,
    )
    .expect("Couldn't create framebuffer");

    // MSAA framebuffer
    let mut m_fbo = if use_msaa {
        let m_fbo = snow::Framebuffer::new(
            window_width,
            window_height,
            gbuffer_layers,
            true,
            true,
            true,
            true,
        );
        if m_fbo.is_ok() {
            Some(m_fbo.unwrap())
        } else {
            None
        }
    } else {
        None
    };

    snow::Framebuffer::unbind(snow::FramebufferBind::Normal);

    // Shaders

    let shaders = asset_loader
        .load_shaders(&config["shaders"])
        .expect("Couldn't load shaders.");

    let program = &shaders["program"];
    let framebuffer_program = &shaders["framebuffer_program"];
    let lightpass_program = &shaders["lightpass_program"];
    let finalpass_program = &shaders["finalpass_program"];
    let portal_pushback_program = &shaders["portal_pushback_program"];
    let unlit_program = &shaders["unlit_program"];
    let post_process_add_program = &shaders["post_process_add_program"];
    let post_process_blur_program = &shaders["post_process_blur_program"];
    let post_process_exposure_program = &shaders["post_process_exposure_program"];
    let debug_program = &shaders["debug_program"];
    let debug_lines_program = &shaders["debug_lines_program"];

    // Load audio

    let stream_handle =
        rodio::OutputStreamBuilder::open_default_stream().expect("Couldn't open audio stream");
    let sink_harp = rodio::Sink::connect_new(&stream_handle.mixer());
    let sink_pad = rodio::Sink::connect_new(&stream_handle.mixer());
    let sink_bass = rodio::Sink::connect_new(&stream_handle.mixer());
    let sink_drum = rodio::Sink::connect_new(&stream_handle.mixer());
    sink_harp.set_volume(volume);
    sink_pad.set_volume(volume);
    sink_bass.set_volume(0.0);
    sink_drum.set_volume(0.0);
    let music_harp_file = File::open("assets/audio/SFail_Harp.mp3").unwrap();
    let music_pad_file = File::open("assets/audio/SFail_Pad.mp3").unwrap();
    let music_bass_file = File::open("assets/audio/SFail_Bass.mp3").unwrap();
    let music_drum_file = File::open("assets/audio/SFail_Drum.mp3").unwrap();
    sink_harp.append(rodio::Decoder::new_looped(music_harp_file).unwrap());
    sink_pad.append(rodio::Decoder::new_looped(music_pad_file).unwrap());
    sink_bass.append(rodio::Decoder::new_looped(music_bass_file).unwrap());
    sink_drum.append(rodio::Decoder::new_looped(music_drum_file).unwrap());

    // Color palette
    let level1_mult = 0.6;
    let level1_shift = 0.3;
    let level2_mult = 0.4;
    let level2_shift = 0.1;
    let debug_colors = [
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 0.0) * level1_mult + Vec3::splat(level1_shift),
        Vec3::new(0.0, 1.0, 0.0) * level1_mult + Vec3::splat(level1_shift),
        Vec3::new(0.0, 0.0, 1.0) * level1_mult + Vec3::splat(level1_shift),
        Vec3::new(1.0, 1.0, 0.0) * level1_mult + Vec3::splat(level1_shift),
        Vec3::new(0.0, 1.0, 1.0) * level1_mult + Vec3::splat(level1_shift),
        Vec3::new(1.0, 0.0, 1.0) * level1_mult + Vec3::splat(level1_shift),
        Vec3::new(1.0, 1.0, 1.0) * level1_mult + Vec3::splat(level1_shift),
        Vec3::new(1.0, 0.0, 0.0) * level2_mult + Vec3::splat(level2_shift),
        Vec3::new(0.0, 1.0, 0.0) * level2_mult + Vec3::splat(level2_shift),
        Vec3::new(0.0, 0.0, 1.0) * level2_mult + Vec3::splat(level2_shift),
        Vec3::new(1.0, 1.0, 0.0) * level2_mult + Vec3::splat(level2_shift),
        Vec3::new(0.0, 1.0, 1.0) * level2_mult + Vec3::splat(level2_shift),
        Vec3::new(1.0, 0.0, 1.0) * level2_mult + Vec3::splat(level2_shift),
        Vec3::new(1.0, 1.0, 1.0) * level2_mult + Vec3::splat(level2_shift),
    ];

    // Light data
    const NUM_LIGHTS: usize = 10;
    let mut light_data = [(0.0, 0.0); NUM_LIGHTS];

    let mut rng = rand::rng();
    let orbit_radius = 2.5;
    let orbit_rate = 0.3;
    let wobble_size = 0.9;
    let wobble_rate = 2.0;

    for i in 0..NUM_LIGHTS {
        let phase = f32::consts::PI * 2.0 * i as f32 / (orbit_rate * NUM_LIGHTS as f32);
        let random = rng.random_range(0.5..2.5);
        light_data[i] = (phase, random);
    }

    const NUM_ROOMS: usize = 3;

    // Define rooms
    let mut phys_world = nova::World::new(&plane);

    let main_program_common = |view, projection, clip_plane: ClipPlane| {
        // TODO: Work out a more efficient way to handle this (probably uniform buffer objects, maybe paired with a program manager)
        program.use_program();
        program.set_vec3(
            "clipPos",
            &(clip_plane.position + -clip_plane.normal * clip_plane.position.length() * 0.01),
        );
        program.set_vec3("clipNormal", &clip_plane.normal);
        program.set_int("albedoTexture", 0);
        program.set_mat4("view_mat", &view);
        program.set_mat4("projection", &projection);
    };

    let draw_main_shader = &|view: &Mat4,
                             projection: &Mat4,
                             world_shift: &Vec3,
                             clip_plane: &ClipPlane,
                             object: &Object| {
        let world_shift_mat = Mat4::from_translation(*world_shift);
        let transform = world_shift_mat
            * Mat4::from_translation(object.transform.position)
            * Mat4::from_quat(object.transform.rotation)
            * Mat4::from_scale(object.scale);
        program.set_mat4("transform", &transform);
        let mut current_texture_slot = 0;
        // TODO: Make this properly dynamic given room prototypes
        program.set_int("albedoTexture", current_texture_slot as i32);
        for material in &object.materials {
            match material {
                Material::Color(color, name) => program.set_vec3(&name, &color),
                Material::Texture(texture, name) => {
                    texture
                        .bind_to_slot(current_texture_slot)
                        .expect("Bad texture slot");
                    program.set_int(name, current_texture_slot as i32);
                    current_texture_slot += 1;
                }
            };
        }
        object.model.bind_and_draw();
    };

    let point_light_shader = &|world_shift: &Vec3, light: &Light| {
        lightpass_program.set_vec3("lightPos", &(light.position + world_shift));
        lightpass_program.set_float("lightRadius", light.radius);
        lightpass_program.set_float("lightStrength", light.strength);
        lightpass_program.set_vec3("lightColor", &light.color);

        plane.bind_and_draw();
    };

    const _ALBEDO_COL_MAT: usize = 0;
    const EMIT_COL_MAT: usize = 1;

    let floor_object = phys_world.add_object(Object {
        transform: Transform {
            position: Vec3::new(0.0, -1.5, 0.0),
            rotation: Quat::IDENTITY,
        },
        scale: Vec3::splat(3.0),
        model: &plane,
        materials: vec![
            Material::Color(Vec3::new(0.3, 0.3, 0.2), "objColor".to_string()),
            Material::Color(Vec3::ZERO, "emitColor".to_string()),
            Material::Texture(&texture3, "albedoTexture".to_string()),
        ],
        callback: draw_main_shader,
        visibile: true,
    });

    let main_model_object = phys_world.add_object(Object {
        transform: Transform {
            position: Vec3::new(-1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
        },
        scale: Vec3::splat(0.5),
        model: &model,
        materials: vec![
            Material::Color(Vec3::new(0.9, 0.8, 0.7), "objColor".to_string()),
            Material::Color(Vec3::ZERO, "emitColor".to_string()),
            Material::Texture(&texture3, "albedoTexture".to_string()),
        ],
        callback: draw_main_shader,
        visibile: true,
    });

    let main_model_object2 = phys_world.add_object(Object {
        transform: Transform {
            position: Vec3::new(-1.0, -3.0, 0.0),
            rotation: Quat::IDENTITY,
        },
        scale: Vec3::splat(0.5),
        model: &model2,
        materials: vec![
            Material::Color(Vec3::new(0.9, 0.8, 0.7), "objColor".to_string()),
            Material::Color(Vec3::ZERO, "emitColor".to_string()),
            Material::Texture(&texture3, "albedoTexture".to_string()),
        ],
        callback: draw_main_shader,
        visibile: true,
    });

    let main_model_object3 = phys_world.add_object(Object {
        transform: Transform {
            position: Vec3::new(-1.0, -3.0, 0.0),
            rotation: Quat::IDENTITY,
        },
        scale: Vec3::splat(0.5),
        model: &model3,
        materials: vec![
            Material::Color(Vec3::new(0.9, 0.8, 0.7), "objColor".to_string()),
            Material::Color(Vec3::ZERO, "emitColor".to_string()),
            Material::Texture(&texture2, "albedoTexture".to_string()),
        ],
        callback: draw_main_shader,
        visibile: true,
    });

    let color_warp = |color: &Vec3| Vec3::new(color.y, color.z, color.x);

    let color_warp2 = |color: &Vec3| Vec3::new(color.z, color.x, color.y);

    let color_warps: [Option<Box<&dyn Fn(&Vec3) -> Vec3>>; NUM_ROOMS] = [
        None,
        Some(Box::new(&color_warp)),
        Some(Box::new(&color_warp2)),
    ];

    let light_data_calc = |phase: f32, rate: f32, time: f32| {
        (
            Vec3::new(
                ((time + phase) * orbit_rate).cos() * orbit_radius,
                1.0 + ((time + phase) * wobble_rate).cos() * wobble_size,
                ((time + phase) * orbit_rate).sin() * orbit_radius,
            ),
            Vec3::new(
                ((time * rate + rate).sin() / 2.0) + 0.5,
                (((time * rate + rate) / 2.0).sin() / 2.0) + 0.5,
                (((time * rate + rate) / 4.0).sin() / 2.0) + 0.5,
            ) * 0.7
                + Vec3::splat(0.2),
        )
    };

    let mut light_objects = [[0; NUM_LIGHTS]; NUM_ROOMS];
    let mut lights = [[0; NUM_LIGHTS]; NUM_ROOMS];
    for j in 0..NUM_ROOMS {
        for (i, (phase, rate)) in light_data.iter().enumerate() {
            let (light_pos, mut light_col) = (light_data_calc)(*phase, *rate, 0.0);
            if let Some(color_warp) = &color_warps[j] {
                light_col = (color_warp)(&light_col);
            }
            light_objects[j][i] = phys_world.add_object(Object {
                transform: Transform {
                    position: light_pos,
                    rotation: Quat::IDENTITY,
                },
                scale: Vec3::splat(if i == 0 { 0.2 } else { 0.1 }),
                model: &cube,
                materials: vec![
                    Material::Color(Vec3::splat(0.0), "objColor".to_string()),
                    Material::Color(light_col, "emitColor".to_string()),
                ],
                callback: draw_main_shader,
                visibile: true,
            });
            lights[j][i] = phys_world.add_light(Light {
                position: light_pos,
                color: light_col,
                radius: 3.0,
                strength: 2.0,
                callback: point_light_shader,
            });
        }
    }

    let mut debug_objs = [[0; 2]; NUM_ROOMS];

    for i in 0..NUM_ROOMS {
        let floor_hit_object = phys_world.add_object(Object {
            transform: Transform {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
            },
            scale: Vec3::splat(0.1),
            model: &ghost_cube,
            materials: vec![
                Material::Color(Vec3::ZERO, "objColor".to_string()),
                Material::Color(Vec3::new(0.9, 0.1, 0.1), "emitColor".to_string()),
            ],
            callback: draw_main_shader,
            visibile: false,
        });

        let model_hit_object = phys_world.add_object(Object {
            transform: Transform {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
            },
            scale: Vec3::splat(0.02),
            model: &ghost_cube,
            materials: vec![
                Material::Color(Vec3::ZERO, "objColor".to_string()),
                Material::Color(Vec3::new(0.2, 0.8, 0.1), "emitColor".to_string()),
            ],
            callback: draw_main_shader,
            visibile: false,
        });

        debug_objs[i] = [floor_hit_object, model_hit_object];
    }

    let mut room1_objs = vec![main_model_object];
    let mut room2_objs = vec![main_model_object3];
    let mut room3_objs = vec![main_model_object2];
    let room_objs = [&mut room1_objs, &mut room2_objs, &mut room3_objs];

    for j in 0..NUM_ROOMS {
        room_objs[j].push(floor_object);
        for obj in light_objects[j] {
            room_objs[j].push(obj);
        }
        for obj in debug_objs[j] {
            room_objs[j].push(obj);
        }
    }

    let room_bounds = AABB::new(Vec3::new(-3.0, -1.5, -3.0), Vec3::new(3.0, 4.5, 3.0));

    let initial_room_prefab = room_map
        .get(initial_room)
        .expect(&format!("The room {} is not loaded", initial_room));
    spawn_room(
        &initial_room_prefab,
        &mut phys_world,
        draw_main_shader,
        point_light_shader,
    );

    /*let room1 = phys_world.add_room(Room {
        callback_id: 0,
        bounds: room_bounds.clone(),
        objects: room1_objs,
        lights: lights[0].iter().map(|light| *light).collect(),
        portals: Vec::new(),
    });

    let room2 = phys_world.add_room(Room {
        callback_id: 0,
        bounds: room_bounds.clone(),
        objects: room2_objs,
        lights: lights[1].iter().map(|light| *light).collect(),
        portals: Vec::new(),
    });

    let room3 = phys_world.add_room(Room {
        callback_id: 0,
        bounds: room_bounds.clone(),
        objects: room3_objs,
        lights: lights[2].iter().map(|light| *light).collect(),
        portals: Vec::new(),
    });

    let portal_size = Vec2::new(4.0, 6.0);
    phys_world.add_portals(
        room1,
        Transform {
            position: Vec3::new(3.0, 1.5, 0.0),
            rotation: Quat::from_euler(
                glam::EulerRot::ZYX,
                0.0,
                -f32::consts::PI / 2.0,
                f32::consts::PI / 2.0,
            ),
        },
        room2,
        Transform {
            position: Vec3::new(0.0, 1.5, -3.0),
            rotation: Quat::from_euler(glam::EulerRot::ZYX, 0.0, 0.0, f32::consts::PI / 2.0),
        },
        portal_size,
    );
    phys_world.add_portals(
        room2,
        Transform {
            position: Vec3::new(3.0, 1.5, 0.0),
            rotation: Quat::from_euler(
                glam::EulerRot::ZYX,
                0.0,
                -f32::consts::PI / 2.0,
                f32::consts::PI / 2.0,
            ),
        },
        room3,
        Transform {
            position: Vec3::new(0.0, 1.5, 3.0),
            rotation: Quat::from_euler(
                glam::EulerRot::ZYX,
                0.0,
                f32::consts::PI,
                f32::consts::PI / 2.0,
            ),
        },
        portal_size,
    );
    phys_world.add_portals(
        room3,
        Transform {
            position: Vec3::new(3.0, 1.5, 0.0),
            rotation: Quat::from_euler(
                glam::EulerRot::ZYX,
                0.0,
                -f32::consts::PI / 2.0,
                f32::consts::PI / 2.0,
            ),
        },
        room1,
        Transform {
            position: Vec3::new(-3.0, 1.5, 0.0),
            rotation: Quat::from_euler(
                glam::EulerRot::ZYX,
                0.0,
                f32::consts::PI / 2.0,
                f32::consts::PI / 2.0,
            ),
        },
        portal_size,
    );
    phys_world.add_portals(
        room2,
        Transform {
            position: Vec3::new(0.0, 1.5, 3.0),
            rotation: Quat::from_euler(
                glam::EulerRot::ZYX,
                0.0,
                f32::consts::PI,
                f32::consts::PI / 2.0,
            ),
        },
        room3,
        Transform {
            position: Vec3::new(0.0, 1.5, -3.0),
            rotation: Quat::from_euler(glam::EulerRot::ZYX, 0.0, 0.0, f32::consts::PI / 2.0),
        },
        portal_size,
    );*/

    // Set up game state

    #[derive(Component)]
    struct Score {
        score: f32,
    }

    fn score_update(mut query: Query<&mut Score>) {
        for mut score in &mut query {
            score.score += 1.0;
            println!("Score: {}", score.score)
        }
    }

    let mut world = World::new();

    world.spawn(Score { score: 0.0 });

    let mut schedule = Schedule::default();

    schedule.add_systems(score_update);

    let mut cam_pos = Vec3::new(0.0, 4.5, 12.0);
    let mut cam_hrot: f32 = 0.0;
    let mut cam_vrot: f32 = -0.3;

    let mut current_room = 0;

    let mut cube_pos = Vec3::ZERO;

    let mut time = glfw.get_time() as f32;
    let start_time = time;

    let mut last_cursor = Vec2::ZERO;
    let mut mouse_captured = false;

    let mut was_debug_pressed = false;
    let mut debug_state = 0;

    while !window.should_close() {
        // Calculate delta time

        let new_time = glfw.get_time() as f32;
        let dt = new_time - time;
        time = new_time;

        // Handle input

        glfw.poll_events();
        for (_, event) in glfw::flush_messages(&events) {
            //println!("{:?}", event);
            match event {
                glfw::WindowEvent::CursorPos(x, y) => {
                    let cursor = Vec2::new(x as f32, y as f32);
                    if mouse_captured {
                        cam_hrot -= (cursor.x - last_cursor.x) * LOOK_X_SENS * dt;
                        cam_vrot -= (cursor.y - last_cursor.y) * LOOK_Y_SENS * dt;

                        if cam_hrot > PI * 2.0 {
                            cam_hrot -= PI * 2.0;
                        }
                        if cam_hrot < -PI * 2.0 {
                            cam_hrot += PI * 2.0;
                        }
                        cam_vrot = cam_vrot.clamp(-PI / 2.0, PI / 2.0);
                    }
                    last_cursor = cursor;
                }
                glfw::WindowEvent::MouseButton(button, Action::Press, _) => match button {
                    glfw::MouseButton::Button1 => {
                        mouse_captured = true;
                        window.set_cursor_mode(glfw::CursorMode::Disabled);
                        window.set_title(MESSAGE_RELEASE);
                    }
                    glfw::MouseButton::Button2 => {
                        mouse_captured = false;
                        window.set_cursor_mode(glfw::CursorMode::Normal);
                        window.set_title(MESSAGE_FOCUS);
                    }
                    _ => {}
                },
                glfw::WindowEvent::FramebufferSize(w, h) => {
                    window_width = w;
                    window_height = h;
                    snow::set_viewport(0, 0, w, h);
                    if let Some(m_fbo) = m_fbo.as_mut() {
                        m_fbo.regen(w, h).expect("Failed to regen framebuffer");
                    }
                    fbo.regen(w, h).expect("Failed to regen framebuffer");
                    effects_fbo_a
                        .regen(w, h)
                        .expect("Failed to regen framebuffer");
                    effects_fbo_b
                        .regen(w, h)
                        .expect("Failed to regen framebuffer");
                    effects_fbo_c
                        .regen(w, h)
                        .expect("Failed to regen framebuffer");
                }
                _ => {}
            }
        }

        //schedule.run(&mut world);

        if action_map.check_action(InputAction::Quit, &window) {
            window.set_should_close(true)
        }

        let mut cam_forward = Vec3::new(-cam_hrot.sin(), 0.0, -cam_hrot.cos());
        let mut cam_side = cam_forward.cross(Vec3::Y);
        let mut cam_view = Vec3::new(0.0, cam_vrot.sin(), 0.0) + cam_vrot.cos() * cam_forward;
        let mut cam_up = cam_side.cross(cam_view);

        let input_vec = action_map.get_vec3(
            &[
                InputAction::Right,
                InputAction::Left,
                InputAction::Up,
                InputAction::Down,
                InputAction::Forward,
                InputAction::Backward,
            ],
            &window,
        );

        let last_pos = cam_pos;

        if !action_map.check_action(InputAction::CubeMod, &window) {
            let move_vec = cam_side * input_vec.x + Vec3::Y * input_vec.y + cam_view * input_vec.z;

            if let Some(move_vec) = move_vec.try_normalize() {
                cam_pos += move_vec * MOVE_SPEED * dt;
            }
        } else {
            let input_vec = Vec3::new(input_vec.x, input_vec.y, -input_vec.z);
            cube_pos += input_vec * MOVE_SPEED * dt;
        }

        let is_debug_pressed = action_map.check_action(InputAction::Debug, &window);
        if was_debug_pressed != is_debug_pressed && is_debug_pressed {
            debug_state = (debug_state + 1) % 4;
        }
        was_debug_pressed = is_debug_pressed;

        // Handle physics
        for portal in &phys_world.rooms[current_room].portals {
            let portal_quad = Portal::get_world_quad(&portal.transform, portal.size);
            if let Some(move_vec) = (cam_pos - last_pos).try_normalize() {
                if Ray::new(last_pos - move_vec * 0.1, move_vec)
                    .unwrap()
                    .vs_quad(&portal_quad)
                    .is_some()
                {
                    if portal_quad.is_in_front(last_pos /*- move_vec * 0.1*/)
                        && !portal_quad.is_in_front(cam_pos /*+ move_vec * 0.1*/)
                    {
                        current_room = portal.target_room;
                        let target_portal =
                            &phys_world.rooms[portal.target_room].portals[portal.target_portal];
                        let portal_move = calc_portals(
                            &Transform {
                                position: cam_pos,
                                rotation: Quat::IDENTITY,
                            },
                            &portal.transform,
                            &target_portal.transform,
                        );
                        cam_pos = portal_move.position;
                        let rotated_axis = portal_move.rotation.mul_vec3(Vec3::X);
                        cam_hrot -= rotated_axis.z.atan2(rotated_axis.x);

                        cam_forward = Vec3::new(-cam_hrot.sin(), 0.0, -cam_hrot.cos());
                        cam_side = cam_forward.cross(Vec3::Y);
                        cam_view =
                            Vec3::new(0.0, cam_vrot.sin(), 0.0) + cam_vrot.cos() * cam_forward;
                        cam_up = cam_side.cross(cam_view);
                        break;
                    }
                }
            }
        }

        // Handle animation

        {
            let main_model_rot = PI * time * 0.1;
            let main_model_object = &mut phys_world.objects[main_model_object];
            main_model_object.transform.rotation = Quat::from_rotation_y(main_model_rot);
            /*
            let main_model_object2 = &mut phys_world.objects[main_model_object2];
            main_model_object2.transform.rotation = Quat::from_rotation_x(main_model_rot * 1.5);

            let main_model_object3 = &mut phys_world.objects[main_model_object3];
            main_model_object3.transform.position = Vec3::new(
                (PI * -time * 0.1).cos() * 2.0,
                (PI * time * 0.3).sin() * 0.3,
                (PI * -time * 0.1).sin() * 2.0,
            );
            main_model_object3.transform.rotation = Quat::from_rotation_y(main_model_rot * 3.0);
            */
        }

        /*for j in 0..NUM_ROOMS {
            for (i, (light_pos, light_col)) in light_data
                .iter()
                .map(|(phase, rate)| (light_data_calc)(*phase, *rate, time))
                .enumerate()
            {
                let mut light_col = light_col;
                if let Some(color_warp) = &color_warps[j] {
                    light_col = (color_warp)(&light_col);
                }
                let light_obj = &mut phys_world.objects[light_objects[j][i]];
                light_obj.transform.position = light_pos;
                match &mut light_obj.materials[EMIT_COL_MAT] {
                    Material::Color(color, _) => *color = light_col,
                    _ => {}
                };

                let light = &mut phys_world.lights[phys_world.rooms[j].lights[i]];
                light.position = light_pos;
                light.color = light_col;
            }
        }*/

        // Handle audio

        let runtime = time - start_time;
        let intensity = -(runtime / 10.0).cos() * 0.5 + 0.5;
        let violence = (-(runtime / 30.0 - f32::consts::PI).cos() * 0.5 + 0.5) * intensity;
        sink_bass.set_volume(intensity * volume);
        sink_drum.set_volume(violence * volume);

        // Render scene

        if let Some(m_fbo) = &m_fbo {
            m_fbo.bind(snow::FramebufferBind::Normal);
        } else {
            fbo.bind(snow::FramebufferBind::Normal);
        }
        snow::set_viewport(0, 0, window_width, window_height);
        snow::clear(true, true, true);

        let mut scene_debugs = Vec::new();
        let mut portal_debugs = Vec::new();

        let camera = Camera {
            position: cam_pos,
            view: cam_view,
            up: cam_up,
            aspect_ratio: window_width as f32 / window_height as f32,
            fov: f32::consts::PI / 3.0,
            near: 0.02,
            far: 1000.0,
        };

        // Handle raycasts

        let floor_plane = Plane::new(Vec3::Y, -1.5).unwrap();
        let ray = Ray::new(camera.position, camera.view).unwrap();

        let plane_hit = ray.vs_plane(&floor_plane);

        for i in 0..NUM_ROOMS {
            let obj = &mut phys_world.objects[debug_objs[i][0]];
            if plane_hit.is_some() && i == current_room {
                let hit_point = camera.position + camera.view * plane_hit.unwrap();
                obj.transform.position = hit_point;
                obj.visibile = true;
            } else {
                obj.visibile = false;
            }
        }

        let ray_hit = phys_world.cast_ray(current_room, ray);

        for i in 0..NUM_ROOMS {
            let obj = &mut phys_world.objects[debug_objs[i][1]];
            if ray_hit
                .as_ref()
                .is_some_and(|ray_hit| i == ray_hit.hit_room)
            {
                obj.transform.position = ray_hit.as_ref().unwrap().hit_point
                    + ray_hit.as_ref().unwrap().hit_normal * 0.1;
                obj.visibile = true;
            } else {
                obj.visibile = false;
            }
        }

        //let draw_debug_plane_3d = |position, normal, size, color| {};

        let draw_debug_normal_3d = |origin: Vec3, direction: Vec3, length: f32, color: Vec3| {
            let normal = direction.clone().normalize();
            let verticality = normal.dot(Vec3::Y).abs();
            let up_vec = if verticality > 0.8 { Vec3::X } else { Vec3::Y };
            let z_axis = normal.cross(up_vec);
            program.use_program();
            let transform = Mat4::from_translation(origin)
                * Mat4::from_mat3(Mat3::from_cols(normal, z_axis.cross(normal), z_axis))
                * Mat4::from_scale(Vec3::splat(length));
            program.set_mat4("transform", &transform);
            program.set_vec3("objColor", &Vec3::splat(0.0));
            program.set_vec3("emitColor", &color);

            unit_line.bind_and_draw();
        };

        /*let draw_debug_plane_2d = |position, normal, size, color| {

        };*/

        let draw_debug_normal_2d = |origin: Vec3, direction: Vec3, length: f32, color: Vec3| {
            let normal = direction.clone().normalize();
            let projected = Vec2::new(normal.x, normal.z);
            debug_lines_program.use_program();
            debug_lines_program.set_vec3("color", &color);
            let angle = normal.z.atan2(normal.x);
            let transform = Mat4::from_translation(origin)
                * Mat4::from_rotation_y(-angle)
                * Mat4::from_scale(Vec3::splat(projected.length() * length));
            debug_lines_program.set_mat4("transform", &transform);
            unit_line.bind_and_draw();
        };

        let draw_scene = |view: &Mat4,
                          projection: &Mat4,
                          world_shift: &Vec3,
                          clip_plane: &ClipPlane,
                          room: usize,
                          scene_debugs: &mut Vec<SceneDebugInfo>| {
            let room = &phys_world.rooms[room];
            white_pixel_texture.bind_to_slot(0);

            (main_program_common)(*view, *projection, clip_plane.clone());
            for obj in &room.objects {
                let obj = &phys_world.objects[*obj];
                if obj.visibile {
                    (obj.callback)(view, projection, world_shift, clip_plane, obj);
                }
            }

            scene_debugs.push(SceneDebugInfo {
                room_origin: *world_shift,
            });
        };

        let draw_steps = build_portal_draw_steps(
            &camera,
            &phys_world.rooms,
            current_room,
            7,
            &mut portal_debugs,
        );

        render_portals(
            &camera,
            &draw_steps,
            &unlit_program,
            &portal_pushback_program,
            &vec![&draw_scene],
            &mut scene_debugs,
        );

        // Blit from multisample
        if let Some(m_fbo) = &m_fbo {
            m_fbo.blit_to(&fbo);
        }

        // Draw framebuffer

        if debug_state <= 1 {
            //Lightpass

            effects_fbo_a.bind(snow::FramebufferBind::Normal);
            snow::clear(true, true, true);

            fbo.color[0].bind_to_slot(0).expect("Bad slot");
            fbo.color[1].bind_to_slot(1).expect("Bad slot");
            fbo.color[2].bind_to_slot(2).expect("Bad slot");

            unsafe {
                glEnable(GL_BLEND);
                glDisable(GL_DEPTH_TEST);
                glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE, GL_SRC_ALPHA, GL_DST_ALPHA);
                glBlendEquationSeparate(GL_FUNC_ADD, GL_MAX);
            }

            plane.bind();
            lightpass_program.use_program();
            lightpass_program.set_int("position", 0);
            lightpass_program.set_int("normal", 1);
            lightpass_program.set_int("albedo", 2);

            let draw_lights = |world_shift: Vec3, room: usize| {
                for light in &phys_world.rooms[room].lights {
                    let light = &phys_world.lights[*light];
                    (light.callback)(&world_shift, light);
                }
            };

            for step in draw_steps {
                (draw_lights)(step.world_shift, step.room_id);
            }

            unsafe {
                glDisable(GL_BLEND);
                glEnable(GL_DEPTH_TEST);
            }

            // Calculate final lighting

            effects_fbo_b.bind(snow::FramebufferBind::Normal);
            snow::clear(true, true, true);

            effects_fbo_a.color[0].bind_to_slot(0).expect("Bad slot");
            fbo.color[3].bind_to_slot(1).expect("Bad slot");
            fbo.color[2].bind_to_slot(2).expect("Bad slot");

            finalpass_program.use_program();
            finalpass_program.set_int("light", 0);
            finalpass_program.set_int("emission", 1);
            finalpass_program.set_int("albedo", 2);
            finalpass_program.set_vec3("ambientLight", &WORLD_LIGHT);

            plane.draw();

            if use_bloom {
                // Bloom, exposure

                effects_fbo_a.bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                effects_fbo_b.color[0].bind_to_slot(0).expect("Bad slot");

                post_process_exposure_program.use_program();
                post_process_exposure_program.set_float("exposureAdd", -0.75);
                post_process_exposure_program.set_float("exposureMul", 1.5);
                post_process_exposure_program.set_int("tex", 0);

                plane.draw();

                // Bloom, first blur

                effects_fbo_c.bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                effects_fbo_a.color[0].bind_to_slot(0).expect("Bad slot");

                post_process_blur_program.use_program();
                post_process_blur_program.set_vec2(
                    "viewportSize",
                    &Vec2::new(window_width as f32, window_height as f32),
                );
                post_process_blur_program.set_float("blurSize", 10.0);
                post_process_blur_program.set_int("blurHorizontal", 1);
                post_process_blur_program.set_float("pixelScalar", 1.0);
                post_process_blur_program.set_int("tex", 0);

                plane.draw();

                // Bloom, second blur

                effects_fbo_a.bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                effects_fbo_c.color[0].bind_to_slot(0).expect("Bad slot");

                post_process_blur_program.set_int("blurHorizontal", 0);

                plane.draw();

                // Bloom, mix

                effects_fbo_c.bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                effects_fbo_a.color[0].bind_to_slot(0).expect("Bad slot");
                effects_fbo_b.color[0].bind_to_slot(1).expect("Bad slot");

                post_process_add_program.use_program();
                post_process_add_program.set_int("tex1", 0);
                post_process_add_program.set_int("tex2", 1);

                plane.draw();
            }

            // Draw to view buffer

            snow::Framebuffer::unbind(snow::FramebufferBind::Normal);
            snow::clear(true, true, true);
            if use_bloom {
                effects_fbo_c.color[0].bind_to_slot(0).expect("Bad slot");
            } else {
                effects_fbo_b.color[0].bind_to_slot(0).expect("Bad slot");
            }
            framebuffer_program.use_program();
            framebuffer_program.set_int("screenTexture", 0);
            framebuffer_program.set_vec3("color", &Vec3::splat(1.0));

            plane.draw();

            if debug_state == 1 {
                unsafe {
                    glDisable(GL_DEPTH_TEST);
                    glPolygonMode(GL_FRONT_AND_BACK, GL_LINE);
                }

                white_pixel_texture.bind_to_slot(0).expect("Bad slot");
                debug_lines_program.use_program();
                debug_lines_program.set_float("aspect", window_width as f32 / window_height as f32);
                debug_lines_program.set_float("scale", 0.02);
                debug_lines_program.set_int("screenTexture", 0);

                plane.bind();
                for (i, scene_debug) in scene_debugs.iter().enumerate() {
                    debug_lines_program
                        .set_vec3("color", &debug_colors[(i + 1) % debug_colors.len()]);
                    let transform = Mat4::from_translation(scene_debug.room_origin)
                        * Mat4::from_scale(Vec3::splat(3.0));
                    debug_lines_program.set_mat4("transform", &transform);
                    plane.draw();
                }

                for (i, portal_debug) in portal_debugs.iter().enumerate() {
                    // Camera view
                    draw_debug_normal_2d(
                        portal_debug.camera_pos,
                        portal_debug.camera_view,
                        ((i + 1) * 3) as f32,
                        debug_colors[(i % 7) + 1 + 7],
                    );

                    /*// FOV Left
                    let camera_right = camera.view.cross(camera.up);
                    let fov_left = (camera.view
                        - camera_right * camera.aspect_ratio * (camera.fov / 2.0).tan())
                    .normalize();
                    let fov_angle = fov_left.z.atan2(fov_left.x);
                    let transform = Mat4::from_translation(portal_debug.camera_pos)
                        * Mat4::from_rotation_y(-fov_angle)
                        * Mat4::from_scale(Vec3::splat(
                            Vec2::new(fov_left.x, fov_left.z).length() * 4.0,
                        ));
                    debug_lines_program.set_mat4("transform", &transform);
                    unit_line.bind_and_draw();

                    // FOV Right
                    let camera_right = camera.view.cross(camera.up);
                    let fov_right = (camera.view
                        + camera_right * camera.aspect_ratio * (camera.fov / 2.0).tan())
                    .normalize();
                    let fov_angle = fov_right.z.atan2(fov_right.x);
                    let transform = Mat4::from_translation(portal_debug.camera_pos)
                        * Mat4::from_rotation_y(-fov_angle)
                        * Mat4::from_scale(Vec3::splat(
                            Vec2::new(fov_left.x, fov_left.z).length() * 4.0,
                        ));
                    debug_lines_program.set_mat4("transform", &transform);
                    unit_line.bind_and_draw();*/

                    /*
                    let portal_quad = Portal::get_world_quad(
                        &portal_debug.portal_in_transform,
                        portal_debug.portal_in_size,
                    );
                    */

                    //if camera.get_frustum().is_quad_visible(&portal_quad) {
                    // Portal in
                    let transform =
                        Mat4::from_translation(portal_debug.portal_in_transform.position)
                            * Mat4::from_quat(portal_debug.portal_in_transform.rotation)
                            * Mat4::from_rotation_z(PI / 2.0);
                    debug_lines_program.set_mat4("transform", &transform);
                    unit_line.draw();

                    let transform =
                        Mat4::from_translation(portal_debug.portal_in_transform.position)
                            * Mat4::from_quat(portal_debug.portal_in_transform.rotation)
                            * Mat4::from_translation(Vec3::new(
                                -portal_debug.portal_in_size.x / 2.0,
                                0.0,
                                0.0,
                            ))
                            * Mat4::from_scale(Vec3::splat(portal_debug.portal_in_size.x));
                    debug_lines_program.set_mat4("transform", &transform);
                    unit_line.draw();

                    // Portal out
                    let transform =
                        Mat4::from_translation(portal_debug.portal_out_transform.position)
                            * Mat4::from_quat(portal_debug.portal_out_transform.rotation)
                            * Mat4::from_rotation_z(PI / 2.0);
                    debug_lines_program.set_mat4("transform", &transform);
                    unit_line.draw();

                    let transform =
                        Mat4::from_translation(portal_debug.portal_out_transform.position)
                            * Mat4::from_quat(portal_debug.portal_out_transform.rotation)
                            * Mat4::from_translation(Vec3::new(
                                -portal_debug.portal_in_size.x / 2.0,
                                0.0,
                                0.0,
                            ))
                            * Mat4::from_scale(Vec3::splat(portal_debug.portal_in_size.x));
                    debug_lines_program.set_mat4("transform", &transform);
                    unit_line.draw();
                    //}

                    // Camera pos
                    let transform = Mat4::from_translation(portal_debug.camera_pos)
                        * Mat4::from_scale(Vec3::splat(0.2));
                    debug_lines_program.set_mat4("transform", &transform);
                    plane.bind_and_draw();

                    for i in 0..5 {
                        draw_debug_normal_2d(
                            portal_debug.frustum.planes[i].origin,
                            portal_debug.frustum.planes[i].normal,
                            3.0,
                            Vec3::splat(0.6),
                        );
                    }
                }

                unsafe {
                    glEnable(GL_DEPTH_TEST);
                    glPolygonMode(GL_FRONT_AND_BACK, GL_FILL);
                }
            }
        } else if debug_state == 2 {
            snow::Framebuffer::unbind(snow::FramebufferBind::Normal);
            snow::clear(true, true, true);

            // GBuffer debug
            debug_program.use_program();
            debug_program.set_int("screenTexture", 0);
            debug_program.set_vec3("color", &Vec3::splat(1.0));
            // Position
            fbo.color[0].bind_to_slot(0).expect("Bad slot");
            snow::set_viewport(0, window_height / 2, window_width / 2, window_height / 2);
            plane.bind_and_draw();

            // Normal
            fbo.color[1].bind_to_slot(0).expect("Bad slot");
            snow::set_viewport(
                window_width / 2,
                window_height / 2,
                window_width / 2,
                window_height / 2,
            );
            plane.draw();

            framebuffer_program.use_program();
            framebuffer_program.set_int("screenTexture", 0);
            framebuffer_program.set_vec3("color", &Vec3::splat(1.0));

            // Albedo
            fbo.color[2].bind_to_slot(0).expect("Bad slot");
            snow::set_viewport(0, 0, window_width / 2, window_height / 2);
            plane.draw();

            // Emit
            fbo.color[3].bind_to_slot(0).expect("Bad slot");
            snow::set_viewport(window_width / 2, 0, window_width / 2, window_height / 2);
            plane.draw();
        } else if debug_state == 3 {
            m_fbo
                .as_ref()
                .unwrap()
                .blit_stencil_to(&effects_fbo_a)
                .expect("Couldn't blit stencil");

            effects_fbo_a.bind(snow::FramebufferBind::Normal);
            snow::clear(true, true, false);

            unsafe {
                glEnable(GL_STENCIL_TEST);
                glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
            }

            for i in 0..debug_colors.len() {
                unsafe {
                    glStencilFunc(GL_EQUAL, i as GLint, 0xFF);
                }
                white_pixel_texture.bind_to_slot(0).expect("Bad slot");
                framebuffer_program.use_program();
                framebuffer_program.set_int("screenTexture", 0);
                framebuffer_program.set_vec3("color", &debug_colors[i]);
                plane.bind_and_draw();
            }
            unsafe {
                glDisable(GL_STENCIL_TEST);
            }

            snow::Framebuffer::unbind(snow::FramebufferBind::Normal);
            snow::clear(true, true, false);

            effects_fbo_a.color[0].bind_to_slot(0).expect("Bad slot");
            framebuffer_program.use_program();
            framebuffer_program.set_int("screenTexture", 0);
            framebuffer_program.set_vec3("color", &Vec3::ONE);
            plane.bind_and_draw();
        }

        VAO::unbind();

        window.swap_buffers();
    }
}
