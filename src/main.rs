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

use bevy_ecs::{
    component::Component,
    resource::Resource,
    schedule::Schedule,
    system::{Commands, Query, Res, ResMut, Single},
    world::World,
};
use control::InputAction;
use crystal::{Camera, ClipPlane, Ray, Transform};
use formation::Model;
use glam::{Mat4, Quat, Vec2, Vec3};
use glfw::{Action, Context, PWindow, WindowEvent};
use hunter::AssetLoader;
use image::{DynamicImage, imageops};
use nova::{
    Light, Material, Object, Portal, Room, SceneDebugInfo, build_portal_draw_steps, calc_portals,
    render_portals,
};
use ogl33::{
    GL_BLEND, GL_CULL_FACE, GL_DEPTH_TEST, GL_FILL, GL_FRONT_AND_BACK, GL_LINE, GL_MULTISAMPLE,
    GL_ONE, glBlendFunc, glDisable, glEnable, glLineWidth, glPolygonMode,
};
use rand::{Rng, rng, rngs::ThreadRng};
use rodio::{OutputStream, Sink};
use room_loader::{EntityPrefab, RoomPrefab};
use snow::{Framebuffer, ShaderProgram, Texture, TextureFilter, VAO};
use yaml_rust::{Yaml, YamlLoader};

const MOVE_SPEED: f32 = 16.0;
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

type SpawnHandler = dyn Fn(
        &mut Vec<usize>,
        &mut Vec<usize>,
        &mut nova::World,
        &EntityPrefab,
        usize,
        &mut ThreadRng,
        &HashMap<String, Model>,
        &mut Commands,
    ) + Sync
    + Send;

#[derive(Clone)]
enum PortalTracker {
    Open { transform: Transform, size: Vec2 },
    Connected { portal_id: usize },
}

struct RoomTracker {
    room_id: usize,
    attachments: Vec<PortalTracker>,
}

fn spawn_room<'a>(
    room_def: &RoomPrefab,
    phys_world: &mut nova::World,
    models: &'a HashMap<String, Model>,
    commands: &mut Commands,
    spawn_handlers: &HashMap<String, Box<SpawnHandler>>,
) -> RoomTracker {
    let mut objects = Vec::new();

    objects.push(phys_world.add_object(Object {
        transform: Transform {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        },
        scale: Vec3::ONE,
        model: models[&room_def.model].clone(),
        materials: vec![
            Material::Color(Vec3::ONE, "objColor".to_string()),
            Material::Color(Vec3::ZERO, "emitColor".to_string()),
            //Material::Texture(&texture3, "albedoTexture".to_string()),
        ],
        callback_id: 0,
        visibile: true,
    }));

    let mut rng = rng();

    let mut lights = Vec::new();
    // TODO: Hold references to static meshes in World, and store in Objects by index
    for entity in &room_def.entities {
        let chance = get_rand(&entity.properties.get("chance"), &mut rng).unwrap_or(1.0);
        if rng.random_range(0.0..=1.0) <= chance {
            if let Some(handler) = spawn_handlers.get(&entity.entity_type) {
                (handler)(
                    &mut objects,
                    &mut lights,
                    phys_world,
                    entity,
                    phys_world.rooms.len(), // TODO: Enforce
                    &mut rng,
                    models,
                    commands,
                );
            }
        }
    }

    let mut attachments = Vec::new();
    for attachment in &room_def.attachments {
        attachments.push(PortalTracker::Open {
            transform: Transform {
                position: attachment.position,
                rotation: attachment.rotation,
            },
            size: Vec2::new(4.0, 6.0),
        });
    }

    let mut aabb = models[&room_def.model]
        .get_aabb()
        .expect("Room model was not loaded correctly");
    aabb.min -= Vec3::splat(20.0);
    aabb.max += Vec3::splat(20.0);
    let room_id = phys_world.add_room(Room {
        callback_id: 0,
        bounds: aabb,
        objects,
        lights,
        portals: Vec::new(),
    });
    RoomTracker {
        room_id,
        attachments,
    }
}

fn ensure_room_filled<'a, 'b>(
    spawned_rooms: &mut Vec<RoomTracker>,
    room_id: usize,
    rng: &mut ThreadRng,
    phys_world: &'b mut nova::World,
    spawnable_rooms: &Vec<String>,
    room_map: &'a HashMap<String, RoomPrefab>,
    spawn_room: &'b mut dyn FnMut(&RoomPrefab, &mut nova::World) -> RoomTracker,
) {
    for source_attachment_idx in 0..spawned_rooms[room_id].attachments.len() {
        match spawned_rooms[room_id].attachments[source_attachment_idx].clone() {
            PortalTracker::Open {
                transform: source_transform,
                size: source_size,
            } => {
                let room_to_spawn = &spawnable_rooms[rng.random_range(0..spawnable_rooms.len())];
                println!("Spawning {}", room_to_spawn);

                let room_prefab = room_map
                    .get(room_to_spawn)
                    .expect(&format!("The {} room is not loaded", room_to_spawn));
                let new_room = spawn_room(room_prefab, phys_world);
                assert!(
                    spawned_rooms.len() == new_room.room_id,
                    "Expected room id to match spawned room length: {}, {}",
                    spawned_rooms.len(),
                    new_room.room_id
                );
                let new_room_id = new_room.room_id;
                spawned_rooms.push(new_room);

                let target_attachment =
                    rng.random_range(0..spawned_rooms[new_room_id].attachments.len());

                let new_room_att1 = match &spawned_rooms[new_room_id].attachments[target_attachment]
                {
                    PortalTracker::Open { transform, size: _ } => transform,
                    _ => panic!("Expected the portal to be unconnected at this point"),
                };
                let (portal_a, portal_b) = phys_world.add_portals(
                    spawned_rooms[room_id].room_id,
                    source_transform.clone(),
                    spawned_rooms[new_room_id].room_id,
                    new_room_att1.clone(),
                    source_size,
                );
                spawned_rooms[room_id].attachments[source_attachment_idx] =
                    PortalTracker::Connected {
                        portal_id: portal_a,
                    };
                spawned_rooms[new_room_id].attachments[target_attachment] =
                    PortalTracker::Connected {
                        portal_id: portal_b,
                    };
            }
            _ => {}
        }
    }
}

fn get_rand(prop: &Option<&room_loader::EntityProp>, rng: &mut ThreadRng) -> Option<f32> {
    match prop {
        Some(prop) => match prop {
            room_loader::EntityProp::Scalar(val) => Some(*val),
            room_loader::EntityProp::Range(range) => Some(rng.random_range(range.0..range.1)),
            _ => None,
        },
        None => None,
    }
}

#[derive(Resource)]
struct Assets {
    asset_loader: AssetLoader,
    models: HashMap<String, Model>,
    textures: HashMap<String, Texture>,
    shaders: HashMap<String, ShaderProgram>,
    rooms: HashMap<String, RoomPrefab>,
    spawnable_rooms: Vec<String>,
}

#[derive(Resource)]
struct Framebuffers {
    main_fbo: Framebuffer,
    multi_fbo: Option<Framebuffer>,
    effects_fbos: [Framebuffer; 4],
    rain_fbos: [Framebuffer; 2],
}

#[derive(Resource)]
struct WindowInfo {
    window: PWindow,
    mouse_captured: bool,
    last_cursor: Vec2,
    width: i32,
    height: i32,
}

#[derive(Resource)]
struct WindowEvents {
    events: Vec<WindowEvent>,
}

#[derive(Resource, Clone)]
struct Config {
    config: Yaml,
    use_msaa: bool,
    use_vsync: bool,
    use_bloom: bool,
    use_rain: bool,
    anisotropic_level: f32,
    volume: f32,
}

#[derive(Resource)]
struct Time {
    start_time: f32,
    time: f32,
    last_time: f32,
    dt: f32,
}

#[derive(Resource)]
struct ActionMap {
    action_map: control::ActionMap,
}

#[derive(Resource)]
struct AudioLayers {
    stream: OutputStream,
    harp: Sink,
    pad: Sink,
    bass: Sink,
    drums: Sink,
}

#[derive(Component)]
struct Player {
    pos: Vec3,
    hrot: f32,
    vrot: f32,
    current_room: usize,
}

#[derive(Component)]
struct Spatial {
    room_id: usize,
    object_id: usize,
    transform: Transform,
    scale: Vec3,
}

#[derive(Component)]
struct LightLink {
    room_id: usize,
    light_id: usize,
    initial_color: Vec3,
    initial_strength: f32,
    initial_radius: f32,
}

#[derive(Component)]
struct Spinner {
    angle: f32,
    rate: f32,
}

#[derive(Resource)]
struct PortalWorld {
    phys_world: nova::World,
}

#[derive(Resource)]
struct AttachmentTracker {
    spawned_rooms: Vec<RoomTracker>,
}

#[derive(Resource)]
struct DebugInfo {
    was_debug_pressed: bool,
    debug_state: i32,
}

#[derive(Resource)]
struct SpawnLogic {
    spawn_logic: HashMap<String, Box<SpawnHandler>>,
}

fn main() {
    const LIGHT_STRENGTH_MULT: f32 = 2.0;
    const LIGHT_RADIUS_MULT: f32 = 1.5;
    let mut spawn_logic: HashMap<String, Box<SpawnHandler>> = HashMap::new();

    spawn_logic.entry("light".to_owned()).insert_entry(Box::new(
        |_objects, lights, phys_world, entity, _room_id, rng, _models, commands| {
            let radius = get_rand(&entity.properties.get("radius"), rng).unwrap_or(1.0);
            let strength = get_rand(&entity.properties.get("strength"), rng).unwrap_or(1.0);
            let red = get_rand(&entity.properties.get("red"), rng).unwrap_or(1.0);
            let green = get_rand(&entity.properties.get("green"), rng).unwrap_or(1.0);
            let blue = get_rand(&entity.properties.get("blue"), rng).unwrap_or(1.0);
            let color = Vec3::new(red, green, blue);
            let light_id = phys_world.add_light(Light {
                position: entity.position,
                callback_id: 0,
                color,
                radius: radius * LIGHT_RADIUS_MULT,
                strength: strength * LIGHT_STRENGTH_MULT,
            });
            commands.spawn(LightLink {
                light_id,
                room_id: 0,
                initial_color: color,
                initial_radius: radius,
                initial_strength: strength,
            });
            lights.push(light_id);
        },
    ));

    spawn_logic
        .entry("shadow".to_owned())
        .insert_entry(Box::new(
            |objects: &mut Vec<usize>,
             lights,
             phys_world,
             entity,
             room_id,
             _rng,
             models,
             commands| {
                let scale = Vec3::splat(3.0);
                let transform = Transform {
                    position: entity.position,
                    rotation: Quat::IDENTITY,
                };
                let object_id = phys_world.add_object(Object {
                    transform: transform.clone(),
                    scale,
                    model: models["shadow"].clone(),
                    materials: vec![
                        Material::Color(Vec3::ONE, "objColor".to_string()),
                        Material::Color(Vec3::ZERO, "emitColor".to_string()),
                        //Material::Texture(&texture3, "albedoTexture".to_string()),
                    ],
                    callback_id: 0,
                    visibile: true,
                });
                commands.spawn((
                    Spatial {
                        object_id,
                        room_id,
                        scale,
                        transform,
                    },
                    Spinner {
                        angle: 0.0,
                        rate: 20.0 / 180.0 * PI,
                    },
                ));
                objects.push(object_id);
                lights.push(phys_world.add_light(Light {
                    position: entity.position + Vec3::Y * 2.0,
                    callback_id: 0,
                    color: Vec3::new(0.9, 0.2, 0.2),
                    radius: 12.0,
                    strength: 2.0,
                }));
            },
        ));
    spawn_logic
        .entry("charge_small".to_owned())
        .insert_entry(Box::new(
            |objects, lights, phys_world, entity, room_id, _rng, models, commands| {
                let scale = Vec3::splat(1.0);
                let transform = Transform {
                    position: entity.position,
                    rotation: Quat::IDENTITY,
                };
                let object_id = phys_world.add_object(Object {
                    transform: transform.clone(),
                    scale,
                    model: models["charge_small"].clone(),
                    materials: vec![
                        Material::Color(Vec3::ONE, "objColor".to_string()),
                        Material::Color(Vec3::ZERO, "emitColor".to_string()),
                        //Material::Texture(&texture3, "albedoTexture".to_string()),
                    ],
                    callback_id: 0,
                    visibile: true,
                });
                commands.spawn((
                    Spatial {
                        object_id,
                        room_id,
                        scale,
                        transform,
                    },
                    Spinner {
                        angle: 0.0,
                        rate: -40.0 / 180.0 * PI,
                    },
                ));
                objects.push(object_id);
                lights.push(phys_world.add_light(Light {
                    position: entity.position + Vec3::Y,
                    callback_id: 0,
                    color: Vec3::new(0.0, 0.8, 0.476),
                    radius: 3.0,
                    strength: 1.0,
                }));
            },
        ));
    spawn_logic
        .entry("charge_tiny".to_owned())
        .insert_entry(Box::new(
            |objects, lights, phys_world, entity, room_id, _rng, models, commands| {
                let scale = Vec3::splat(1.0);
                let transform = Transform {
                    position: entity.position,
                    rotation: Quat::IDENTITY,
                };
                let object_id = phys_world.add_object(Object {
                    transform: transform.clone(),
                    scale,
                    model: models["charge_tiny"].clone(),
                    materials: vec![
                        Material::Color(Vec3::ONE, "objColor".to_string()),
                        Material::Color(Vec3::ZERO, "emitColor".to_string()),
                        //Material::Texture(&texture3, "albedoTexture".to_string()),
                    ],
                    callback_id: 0,
                    visibile: true,
                });
                commands.spawn((
                    Spatial {
                        object_id,
                        room_id,
                        scale,
                        transform,
                    },
                    Spinner {
                        angle: 0.0,
                        rate: -50.0 / 180.0 * PI,
                    },
                ));
                objects.push(object_id);
                lights.push(phys_world.add_light(Light {
                    position: entity.position + Vec3::Y * 0.6,
                    callback_id: 0,
                    color: Vec3::new(0.0, 0.8, 0.476),
                    radius: 2.0,
                    strength: 1.0,
                }));
            },
        ));
    spawn_logic.entry("sylva".to_owned()).insert_entry(Box::new(
        |objects, _lights, phys_world, entity, room_id, _rng, models, commands| {
            let scale = Vec3::splat(6.0);
            let transform = Transform {
                position: entity.position,
                rotation: Quat::IDENTITY,
            };
            let object_id = phys_world.add_object(Object {
                transform: transform.clone(),
                scale,
                model: models["sylva"].clone(),
                materials: vec![
                    Material::Color(Vec3::ONE, "objColor".to_string()),
                    Material::Color(Vec3::ZERO, "emitColor".to_string()),
                    //Material::Texture(&texture3, "albedoTexture".to_string()),
                ],
                callback_id: 0,
                visibile: true,
            });
            commands.spawn((
                Spatial {
                    object_id,
                    room_id,
                    scale,
                    transform,
                },
                Spinner {
                    angle: 0.0,
                    rate: 20.0 / 180.0 * PI,
                },
            ));
            objects.push(object_id);
        },
    ));

    // Load config

    let config = {
        let config = YamlLoader::load_from_str(
            fs::read_to_string("assets/config.yaml")
                .expect("Couldn't read 'assets/config.yaml'")
                .as_str(),
        )
        .expect("Failed to load config: ")[0]
            .clone();

        Config {
            use_msaa: config["graphics"]["msaa"].as_bool().unwrap_or(true),
            anisotropic_level: config["graphics"]["anisotropic_level"]
                .as_f64()
                .unwrap_or(8.0) as f32,
            use_vsync: config["graphics"]["vsync"].as_bool().unwrap_or(true),
            use_bloom: config["graphics"]["bloom"].as_bool().unwrap_or(true),
            use_rain: config["graphics"]["rain"].as_bool().unwrap_or(true),
            volume: config["audio"]["volume"].as_f64().unwrap_or(1.0) as f32,
            config: config.clone(),
        }
    };

    let window_width = config.config["window"]["width"].as_i64().unwrap_or(512) as i32;
    let window_height = config.config["window"]["height"].as_i64().unwrap_or(512) as i32;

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

    if config.config["focus_on_start"].as_bool().unwrap_or(true) {
        window.focus();
    }

    if config.use_vsync {
        glfw.set_swap_interval(glfw::SwapInterval::Sync(1));
    }

    snow::load_opengl_functions(&mut window);

    snow::set_viewport(0, 0, window_width, window_height);

    snow::set_clear_color(Vec3::ZERO); //WORLD_LIGHT);

    let plane = formation::Model::gen_plane(true).expect("Could not generate plane");
    let portal_model =
        formation::Model::gen_portal_surface(true).expect("Could not generate portal model");
    let unit_line = formation::Model::gen_line().expect("Could not generate line");

    let initial_room = config.config["initial_room"]
        .as_str()
        .expect("Initial room not formatted correctly")
        .to_owned();

    let assets = {
        let mut asset_loader =
            AssetLoader::new(&config.config["paths"]).expect("Couldn't start asset loader");
        // Load model
        let models = asset_loader
            .load_models(&config.config["models"])
            .expect("Could not load models");

        // Load texture

        let textures = asset_loader
            .load_textures(&config.config["textures"], config.anisotropic_level)
            .expect("Could not load textures");

        // Shaders

        let shaders = asset_loader
            .load_shaders(&config.config["shaders"])
            .expect("Couldn't load shaders.");

        let room_list: Vec<String> = config.config["rooms"]
            .as_vec()
            .expect("Room list is not formatted correctly")
            .iter()
            .filter(|r| r.as_str().is_some())
            .map(|r| r.as_str().unwrap().to_owned())
            .collect();
        let spawnable_rooms: Vec<String> = room_list
            .iter()
            .filter(|room| room.as_str() != initial_room)
            .map(|s| s.clone())
            .collect();
        println!("Spawnable rooms: {:?}", spawnable_rooms);

        let mut rooms = HashMap::new();

        for room in &room_list {
            match RoomPrefab::from_file(&format!("assets/rooms/{}.yaml", room)) {
                Ok(room_prefab) => {
                    rooms.entry(room.clone()).insert_entry(room_prefab);
                }
                Err(e) => println!("Could not load room: {}", e),
            }
        }

        Assets {
            asset_loader,
            models,
            textures,
            shaders,
            rooms,
            spawnable_rooms,
        }
    };

    unsafe {
        glEnable(GL_CULL_FACE);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_MULTISAMPLE);
        glLineWidth(2.0);
    }

    // Create framebuffers

    let framebuffers = {
        let gbuffer_layers = 4;

        let new_fx_fbo = |nearest, stencil| {
            snow::Framebuffer::new(
                window_width,
                window_height,
                1,
                false,
                true,
                false,
                stencil,
                if nearest {
                    TextureFilter::Nearest
                } else {
                    TextureFilter::Linear
                },
            )
            .expect("Couldn't create framebuffer")
        };

        // Effects framebuffers
        let effects_fbo_a = new_fx_fbo(true, true);
        let effects_fbo_b = new_fx_fbo(true, true);
        let effects_fbo_c = new_fx_fbo(true, true);
        let effects_fbo_d = new_fx_fbo(true, true);

        let rain_fbo_a = new_fx_fbo(false, false);
        let rain_fbo_b = new_fx_fbo(false, false);

        // GBuffer
        let fbo = snow::Framebuffer::new(
            window_width,
            window_height,
            gbuffer_layers,
            false,
            true,
            true,
            true,
            snow::TextureFilter::Nearest,
        )
        .expect("Couldn't create framebuffer");

        // MSAA framebuffer
        let m_fbo = if config.use_msaa {
            let m_fbo = snow::Framebuffer::new(
                window_width,
                window_height,
                gbuffer_layers,
                true,
                true,
                true,
                true,
                snow::TextureFilter::Nearest,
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

        Framebuffers {
            main_fbo: fbo,
            multi_fbo: m_fbo,
            effects_fbos: [effects_fbo_a, effects_fbo_b, effects_fbo_c, effects_fbo_d],
            rain_fbos: [rain_fbo_a, rain_fbo_b],
        }
    };

    // Load audio

    let audio_layers = {
        let stream_handle =
            rodio::OutputStreamBuilder::open_default_stream().expect("Couldn't open audio stream");
        let sink_harp = rodio::Sink::connect_new(&stream_handle.mixer());
        let sink_pad = rodio::Sink::connect_new(&stream_handle.mixer());
        let sink_bass = rodio::Sink::connect_new(&stream_handle.mixer());
        let sink_drum = rodio::Sink::connect_new(&stream_handle.mixer());
        sink_harp.set_volume(config.volume);
        sink_pad.set_volume(config.volume);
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

        AudioLayers {
            stream: stream_handle,
            harp: sink_harp,
            pad: sink_pad,
            bass: sink_bass,
            drums: sink_drum,
        }
    };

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

    let main_program_common = |view, projection, clip_plane: ClipPlane, program: &ShaderProgram| {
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
                             object: &Object,
                             program: &ShaderProgram| {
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

    let point_light_shader = &|world_shift: &Vec3, light: &Light, program: &ShaderProgram| {
        program.set_vec3("lightPos", &(light.position + world_shift));
        program.set_float("lightRadius", light.radius);
        program.set_float("lightStrength", light.strength);
        program.set_vec3("lightColor", &light.color);

        plane.bind_and_draw();
    };

    let object_shader_callbacks = [draw_main_shader];
    let light_shader_callbacks = [point_light_shader];

    const _ALBEDO_COL_MAT: usize = 0;
    const _EMIT_COL_MAT: usize = 1;

    let mut rng = rng();

    // Set up game state

    fn setup(
        mut commands: Commands,
        mut phys_world: ResMut<PortalWorld>,
        mut room_trackers: ResMut<AttachmentTracker>,
        assets: Res<Assets>,
        spawn_logic: Res<SpawnLogic>,
    ) {
        let initial_room = "core".to_owned();
        let initial_room_prefab = assets
            .rooms
            .get(&initial_room)
            .expect(&format!("The room {} is not loaded", initial_room));
        let init_room = spawn_room(
            &initial_room_prefab,
            &mut phys_world.phys_world,
            &assets.models,
            &mut commands,
            &spawn_logic.spawn_logic,
        );
        let mut spawned_rooms = &mut room_trackers.spawned_rooms;
        assert!(
            spawned_rooms.len() == init_room.room_id,
            "Expected room id to match spawned room length: {}, {}",
            spawned_rooms.len(),
            init_room.room_id
        );

        let mut rng = rand::rng();

        spawned_rooms.push(init_room);
        ensure_room_filled(
            &mut spawned_rooms,
            0,
            &mut rng,
            &mut phys_world.phys_world,
            &assets.spawnable_rooms,
            &assets.rooms,
            &mut |room_def, phys_world| {
                spawn_room(
                    room_def,
                    phys_world,
                    &assets.models,
                    &mut commands,
                    &spawn_logic.spawn_logic,
                )
            },
        );
    }

    fn update_audio(time: Res<Time>, config: Res<Config>, audio_layers: Res<AudioLayers>) {
        let runtime = time.time - time.start_time;
        let intensity = -(runtime / 10.0).cos() * 0.5 + 0.5;
        let violence = (-(runtime / 30.0 - f32::consts::PI).cos() * 0.5 + 0.5) * intensity;
        audio_layers.bass.set_volume(intensity * config.volume);
        audio_layers.drums.set_volume(violence * config.volume);
    }

    fn update_time(mut time: ResMut<Time>) {
        time.dt = time.time - time.last_time;
        time.last_time = time.time;
    }

    fn update_player_move(
        mut commands: Commands,
        mut cam: Single<&mut Player>,
        window_info: Res<WindowInfo>,
        action_map: Res<ActionMap>,
        mut phys_world: ResMut<PortalWorld>,
        mut room_trackers: ResMut<AttachmentTracker>,
        time: Res<Time>,
        assets: Res<Assets>,
        spawn_logic: Res<SpawnLogic>,
    ) {
        let mut cam_forward = Vec3::new(-cam.hrot.sin(), 0.0, -cam.hrot.cos());
        let mut cam_side = cam_forward.cross(Vec3::Y);
        let mut cam_view = Vec3::new(0.0, cam.vrot.sin(), 0.0) + cam.vrot.cos() * cam_forward;
        let mut cam_up = cam_side.cross(cam_view);

        let input_vec = action_map.action_map.get_vec3(
            &[
                InputAction::Right,
                InputAction::Left,
                InputAction::Up,
                InputAction::Down,
                InputAction::Forward,
                InputAction::Backward,
            ],
            &window_info.window,
        );

        let last_pos = cam.pos;

        let move_vec = cam_side * input_vec.x + Vec3::Y * input_vec.y + cam_view * input_vec.z;

        if let Some(move_vec) = move_vec.try_normalize() {
            cam.pos += move_vec * MOVE_SPEED * time.dt;
        }

        // Handle physics
        for portal in &phys_world.phys_world.rooms[cam.current_room].portals {
            let portal_quad = Portal::get_world_quad(&portal.transform, portal.size);
            if let Some(move_vec) = (cam.pos - last_pos).try_normalize() {
                if Ray::new(last_pos - move_vec * 0.1, move_vec)
                    .unwrap()
                    .vs_quad(&portal_quad)
                    .is_some()
                {
                    if portal_quad.is_in_front(last_pos /*- move_vec * 0.1*/)
                        && !portal_quad.is_in_front(cam.pos /*+ move_vec * 0.1*/)
                    {
                        cam.current_room = portal.target_room;
                        let target_portal = &phys_world.phys_world.rooms[portal.target_room]
                            .portals[portal.target_portal];
                        let portal_move = calc_portals(
                            &Transform {
                                position: cam.pos,
                                rotation: Quat::IDENTITY,
                            },
                            &portal.transform,
                            &target_portal.transform,
                        );
                        cam.pos = portal_move.position;
                        let rotated_axis = portal_move.rotation.mul_vec3(Vec3::X);
                        cam.hrot -= rotated_axis.z.atan2(rotated_axis.x);

                        cam_forward = Vec3::new(-cam.hrot.sin(), 0.0, -cam.hrot.cos());
                        cam_side = cam_forward.cross(Vec3::Y);
                        cam_view =
                            Vec3::new(0.0, cam.vrot.sin(), 0.0) + cam.vrot.cos() * cam_forward;
                        cam_up = cam_side.cross(cam_view);

                        let mut rng = rand::rng();

                        ensure_room_filled(
                            &mut room_trackers.spawned_rooms,
                            cam.current_room,
                            &mut rng,
                            &mut phys_world.phys_world,
                            &assets.spawnable_rooms,
                            &assets.rooms,
                            &mut |room_def, phys_world| {
                                spawn_room(
                                    room_def,
                                    phys_world,
                                    &assets.models,
                                    &mut commands,
                                    &spawn_logic.spawn_logic,
                                )
                            },
                        );
                        break;
                    }
                }
            }
        }
    }

    fn handle_window_events(
        mut window_info: ResMut<WindowInfo>,
        window_events: Res<WindowEvents>,
        action_map: Res<ActionMap>,
        mut framebuffers: ResMut<Framebuffers>,
        time: Res<Time>,
        mut cam: Single<&mut Player>,
    ) {
        for event in &window_events.events {
            match event {
                glfw::WindowEvent::CursorPos(x, y) => {
                    let cursor = Vec2::new(*x as f32, *y as f32);
                    if window_info.mouse_captured {
                        cam.hrot -= (cursor.x - window_info.last_cursor.x) * LOOK_X_SENS * time.dt;
                        cam.vrot -= (cursor.y - window_info.last_cursor.y) * LOOK_Y_SENS * time.dt;

                        if cam.hrot > PI * 2.0 {
                            cam.hrot -= PI * 2.0;
                        }
                        if cam.hrot < -PI * 2.0 {
                            cam.hrot += PI * 2.0;
                        }
                        cam.vrot = cam.vrot.clamp(-PI / 2.0, PI / 2.0);
                    }
                    window_info.last_cursor = cursor;
                }
                glfw::WindowEvent::MouseButton(button, Action::Press, _) => match button {
                    glfw::MouseButton::Button1 => {
                        window_info.mouse_captured = true;
                        window_info
                            .window
                            .set_cursor_mode(glfw::CursorMode::Disabled);
                        window_info.window.set_title(MESSAGE_RELEASE);
                    }
                    glfw::MouseButton::Button2 => {
                        window_info.mouse_captured = false;
                        window_info.window.set_cursor_mode(glfw::CursorMode::Normal);
                        window_info.window.set_title(MESSAGE_FOCUS);
                    }
                    _ => {}
                },
                glfw::WindowEvent::FramebufferSize(w, h) => {
                    window_info.width = *w;
                    window_info.height = *h;
                    snow::set_viewport(0, 0, window_info.width, window_info.height);
                    if let Some(m_fbo) = framebuffers.multi_fbo.as_mut() {
                        m_fbo
                            .regen(window_info.width, window_info.height)
                            .expect("Failed to regen framebuffer");
                    }
                    framebuffers
                        .main_fbo
                        .regen(window_info.width, window_info.height)
                        .expect("Failed to regen framebuffer");
                    for framebuffer in &mut framebuffers.effects_fbos {
                        framebuffer
                            .regen(window_info.width, window_info.height)
                            .expect("Failed to regen framebuffer");
                    }
                    for framebuffer in &mut framebuffers.rain_fbos {
                        framebuffer
                            .regen(window_info.width, window_info.height)
                            .expect("Failed to regen framebuffer");
                    }
                }
                _ => {}
            }
        }

        if action_map
            .action_map
            .check_action(InputAction::Quit, &window_info.window)
        {
            window_info.window.set_should_close(true)
        }
    }

    fn handle_debug_update(
        mut debug_info: ResMut<DebugInfo>,
        action_map: Res<ActionMap>,
        window_info: Res<WindowInfo>,
    ) {
        let is_debug_pressed = action_map
            .action_map
            .check_action(InputAction::Debug, &window_info.window);
        if debug_info.was_debug_pressed != is_debug_pressed && is_debug_pressed {
            debug_info.debug_state = (debug_info.debug_state + 1) % 3;
        }
        debug_info.was_debug_pressed = is_debug_pressed;
    }

    fn light_pulse(
        mut lights: Query<&mut LightLink>,
        time: Res<Time>,
        mut phys_world: ResMut<PortalWorld>,
    ) {
        for light in lights.iter_mut() {
            phys_world.phys_world.lights[light.light_id].strength =
                time.time.sin() * 0.2 + light.initial_strength;
        }
    }

    fn spinners(
        mut spinners: Query<(&mut Spinner, &mut Spatial)>,
        mut phys_world: ResMut<PortalWorld>,
        time: Res<Time>,
    ) {
        for (mut spinner, mut obj) in spinners.iter_mut() {
            spinner.angle += time.dt * spinner.rate;
            obj.transform.rotation = Quat::from_rotation_y(spinner.angle);
            phys_world.phys_world.objects[obj.object_id]
                .transform
                .rotation = obj.transform.rotation;
        }
    }

    let mut world = World::new();

    let time = glfw.get_time() as f32;
    world.insert_resource(Time {
        time,
        start_time: time,
        last_time: time,
        dt: 0.0,
    });
    world.insert_resource(config.clone());
    world.insert_resource(audio_layers);
    world.insert_resource(assets);
    world.insert_resource(framebuffers);
    world.insert_resource(WindowInfo {
        window,
        mouse_captured: false,
        last_cursor: Vec2::ZERO,
        width: window_width,
        height: window_height,
    });
    world.insert_resource(WindowEvents { events: Vec::new() });
    world.insert_resource(ActionMap {
        action_map: control::ActionMap::new(&config.config["keyconfig"]).unwrap(),
    });
    world.insert_resource(PortalWorld {
        phys_world: nova::World::new(),
    });
    world.insert_resource(DebugInfo {
        debug_state: 0,
        was_debug_pressed: false,
    });
    world.insert_resource(AttachmentTracker {
        spawned_rooms: Vec::new(),
    });
    world.insert_resource(SpawnLogic { spawn_logic });

    //world.spawn(Score { score: 0.0 });

    let camera_ent = world
        .spawn(Player {
            pos: Vec3::new(0.0, 4.5, 12.0),
            hrot: 0.0,
            vrot: -0.3,
            current_room: 0,
        })
        .id();

    let mut init_sched = Schedule::default();
    let mut pre_input_sched = Schedule::default();
    let mut schedule = Schedule::default();

    init_sched.add_systems(setup);
    pre_input_sched.add_systems(update_time);
    schedule
        .add_systems(handle_window_events)
        .add_systems(handle_debug_update)
        .add_systems(update_player_move)
        //.add_systems(light_pulse)
        .add_systems(spinners)
        .add_systems(update_audio);

    init_sched.run(&mut world);

    let mut is_odd_frame = false;

    while !world
        .get_resource::<WindowInfo>()
        .unwrap()
        .window
        .should_close()
    {
        let mut time = world.get_resource_mut::<Time>().unwrap();
        time.time = glfw.get_time() as f32;

        pre_input_sched.run(&mut world);

        glfw.poll_events();
        let mut window_events = world.get_resource_mut::<WindowEvents>().unwrap();
        window_events.events.clear();
        for (_, event) in glfw::flush_messages(&events) {
            window_events.events.push(event);
        }

        schedule.run(&mut world);

        // Render scene

        let framebuffers = &world.get_resource::<Framebuffers>().unwrap();
        let phys_world = &world.get_resource::<PortalWorld>().unwrap().phys_world;
        let window_info = &world.get_resource::<WindowInfo>().unwrap();
        let window_width = window_info.width;
        let window_height = window_info.height;
        if let Some(m_fbo) = &framebuffers.multi_fbo {
            m_fbo.bind(snow::FramebufferBind::Normal);
        } else {
            framebuffers.main_fbo.bind(snow::FramebufferBind::Normal);
        }
        snow::set_viewport(0, 0, window_width, window_height);
        snow::clear(true, true, true);

        let mut scene_debugs = Vec::new();
        let mut portal_debugs = Vec::new();

        let cam = world.entity(camera_ent).get::<Player>().unwrap();

        // TODO: Duplicated code
        let cam_forward = Vec3::new(-cam.hrot.sin(), 0.0, -cam.hrot.cos());
        let cam_side = cam_forward.cross(Vec3::Y);
        let cam_view = Vec3::new(0.0, cam.vrot.sin(), 0.0) + cam.vrot.cos() * cam_forward;
        let cam_up = cam_side.cross(cam_view);
        // End duplicated code

        let camera = Camera {
            position: cam.pos,
            view: cam_view,
            up: cam_up,
            aspect_ratio: window_width as f32 / window_height as f32,
            fov: f32::consts::PI / 3.0,
            near: 0.02,
            far: 1000.0,
        };

        let assets = world.get_resource::<Assets>().unwrap();
        let program = &assets.shaders["program"];
        let framebuffer_program = &assets.shaders["framebuffer_program"];
        let lightpass_program = &assets.shaders["lightpass_program"];
        let finalpass_program = &assets.shaders["finalpass_program"];
        let portal_pushback_program = &assets.shaders["portal_pushback_program"];
        let unlit_program = &assets.shaders["unlit_program"];
        let post_process_add_program = &assets.shaders["post_process_add_program"];
        let post_process_blur_program = &assets.shaders["post_process_blur_program"];
        let post_process_exposure_program = &assets.shaders["post_process_exposure_program"];
        let debug_program = &assets.shaders["debug_program"];
        let debug_lines_program = &assets.shaders["debug_lines_program"];
        let rain_program = &assets.shaders["rain_program"];
        let post_process_offset_program = &assets.shaders["post_process_offset_program"];

        let white_pixel_texture = &assets.textures["Pixel"];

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
            white_pixel_texture.bind_to_slot(0).expect("Bad slot");

            (main_program_common)(*view, *projection, clip_plane.clone(), program);
            for obj in &room.objects {
                let obj = &phys_world.objects[*obj];
                if obj.visibile {
                    (object_shader_callbacks[obj.callback_id])(
                        view,
                        projection,
                        world_shift,
                        clip_plane,
                        obj,
                        program,
                    );
                }
            }

            scene_debugs.push(SceneDebugInfo {
                room_origin: *world_shift,
            });
        };

        let draw_steps = build_portal_draw_steps(
            &camera,
            &phys_world.rooms,
            cam.current_room,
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
            &portal_model,
        );

        // Blit from multisample
        if let Some(m_fbo) = &framebuffers.multi_fbo {
            m_fbo.blit_to(&framebuffers.main_fbo);
        }

        // Draw framebuffer

        let debug_state = world.get_resource::<DebugInfo>().unwrap().debug_state;
        if debug_state <= 1 {
            //Lightpass

            framebuffers.effects_fbos[0].bind(snow::FramebufferBind::Normal);
            snow::clear(true, true, true);

            framebuffers.main_fbo.color[0]
                .bind_to_slot(0)
                .expect("Bad slot");
            framebuffers.main_fbo.color[1]
                .bind_to_slot(1)
                .expect("Bad slot");
            framebuffers.main_fbo.color[2]
                .bind_to_slot(2)
                .expect("Bad slot");

            unsafe {
                glEnable(GL_BLEND);
                glDisable(GL_DEPTH_TEST);
                glBlendFunc(GL_ONE, GL_ONE);
                //glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE, GL_SRC_ALPHA, GL_DST_ALPHA);
                //glBlendEquationSeparate(GL_FUNC_ADD, GL_MAX);
            }

            plane.bind();
            lightpass_program.use_program();
            lightpass_program.set_int("position", 0);
            lightpass_program.set_int("normal", 1);
            lightpass_program.set_int("albedo", 2);

            let draw_lights = |world_shift: Vec3, room: usize| {
                for light in &phys_world.rooms[room].lights {
                    let light = &phys_world.lights[*light];
                    (light_shader_callbacks[light.callback_id])(
                        &world_shift,
                        light,
                        lightpass_program,
                    );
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

            framebuffers.effects_fbos[1].bind(snow::FramebufferBind::Normal);
            snow::clear(true, true, true);

            framebuffers.effects_fbos[0].color[0]
                .bind_to_slot(0)
                .expect("Bad slot");
            framebuffers.main_fbo.color[3]
                .bind_to_slot(1)
                .expect("Bad slot");
            framebuffers.main_fbo.color[2]
                .bind_to_slot(2)
                .expect("Bad slot");

            finalpass_program.use_program();
            finalpass_program.set_int("light", 0);
            finalpass_program.set_int("emission", 1);
            finalpass_program.set_int("albedo", 2);
            finalpass_program.set_vec3("ambientLight", &WORLD_LIGHT);

            plane.draw();

            // Rain effect

            if config.use_rain {
                rain_program.use_program();
                let source = &framebuffers.rain_fbos[if is_odd_frame { 0 } else { 1 }];
                let target = &framebuffers.rain_fbos[if is_odd_frame { 1 } else { 0 }];
                source.color[0].bind_to_slot(0).expect("Bad slot");
                target.bind(snow::FramebufferBind::Normal);

                let is_under_sky = true; // TODO: raycast to sky
                let look_up_percent = cam.vrot / (PI / 2.0);
                let num_drops =
                    if rng.random_range(0.0..1.0) < 0.3 && is_under_sky && look_up_percent > 0.0 {
                        rng.random_range(0.0..(0.7 + 12.5 * look_up_percent)) as i32
                    } else {
                        0
                    };
                let mut drops = Vec::new();
                for _i in 0..num_drops {
                    drops.push(Vec2::new(
                        rng.random_range(0.0..1.0),
                        rng.random_range(0.0..0.95),
                    ));
                }

                rain_program.set_int("tex1", 0);
                rain_program.set_vec2(
                    "viewportSize",
                    &Vec2::new(window_width as f32, window_height as f32),
                );
                rain_program.set_vec2v("rainDrops", &drops);
                rain_program.set_int("numDrops", num_drops);
                rain_program.set_float("angle", 0.1);
                rain_program.set_float("strength", 170.0);
                rain_program.set_float("size", 6.0);

                plane.draw();

                framebuffers.effects_fbos[3].bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                framebuffers.effects_fbos[1].color[0]
                    .bind_to_slot(0)
                    .expect("Bad slot");
                target.color[0].bind_to_slot(1).expect("Bad slot");
                post_process_offset_program.use_program();
                post_process_offset_program.set_int("tex1", 0);
                post_process_offset_program.set_int("tex2", 1);

                plane.draw();

                is_odd_frame = !is_odd_frame;
            }

            if config.use_bloom {
                // Bloom, exposure

                framebuffers.effects_fbos[0].bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                framebuffers.effects_fbos[if config.use_rain { 3 } else { 1 }].color[0]
                    .bind_to_slot(0)
                    .expect("Bad slot");

                post_process_exposure_program.use_program();
                post_process_exposure_program.set_float("exposureAdd", -0.75);
                post_process_exposure_program.set_float("exposureMul", 1.5);
                post_process_exposure_program.set_int("tex", 0);

                plane.draw();

                // Bloom, first blur

                framebuffers.effects_fbos[2].bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                framebuffers.effects_fbos[0].color[0]
                    .bind_to_slot(0)
                    .expect("Bad slot");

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

                framebuffers.effects_fbos[0].bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                framebuffers.effects_fbos[2].color[0]
                    .bind_to_slot(0)
                    .expect("Bad slot");

                post_process_blur_program.set_int("blurHorizontal", 0);

                plane.draw();

                // Bloom, mix

                framebuffers.effects_fbos[2].bind(snow::FramebufferBind::Normal);
                snow::clear(true, true, true);

                framebuffers.effects_fbos[0].color[0]
                    .bind_to_slot(0)
                    .expect("Bad slot");
                framebuffers.effects_fbos[if config.use_rain { 3 } else { 1 }].color[0]
                    .bind_to_slot(1)
                    .expect("Bad slot");

                post_process_add_program.use_program();
                post_process_add_program.set_int("tex1", 0);
                post_process_add_program.set_int("tex2", 1);

                plane.draw();
            }

            // Draw to view buffer

            snow::Framebuffer::unbind(snow::FramebufferBind::Normal);
            snow::clear(true, true, true);
            if config.use_bloom {
                framebuffers.effects_fbos[2].color[0]
                    .bind_to_slot(0)
                    .expect("Bad slot");
            } else {
                framebuffers.effects_fbos[1].color[0]
                    .bind_to_slot(0)
                    .expect("Bad slot");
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
            framebuffers.main_fbo.color[0]
                .bind_to_slot(0)
                .expect("Bad slot");
            snow::set_viewport(0, window_height / 2, window_width / 2, window_height / 2);
            plane.bind_and_draw();

            // Normal
            framebuffers.main_fbo.color[1]
                .bind_to_slot(0)
                .expect("Bad slot");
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
            framebuffers.main_fbo.color[2]
                .bind_to_slot(0)
                .expect("Bad slot");
            snow::set_viewport(0, 0, window_width / 2, window_height / 2);
            plane.draw();

            // Emit
            framebuffers.main_fbo.color[3]
                .bind_to_slot(0)
                .expect("Bad slot");
            snow::set_viewport(window_width / 2, 0, window_width / 2, window_height / 2);
            plane.draw();
        }

        VAO::unbind();

        let mut window_info = world.get_resource_mut::<WindowInfo>().unwrap();
        window_info.window.swap_buffers();
    }
}
