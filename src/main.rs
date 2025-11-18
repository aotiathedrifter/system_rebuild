extern crate glfw;

mod control;
mod crystal;
mod formation;
mod hunter;
mod nova;
mod room_loader;
mod snow;
mod worldgen;

use core::f32;
use std::{
    array::from_fn,
    collections::HashMap,
    f32::consts::PI,
    fs::{self, File},
    io::{Cursor, Read},
};

use bevy_ecs::{
    component::Component,
    entity::Entity,
    event::{Event, EventReader, EventRegistry, EventWriter},
    query::{Added, Changed, With, Without},
    resource::Resource,
    schedule::{IntoScheduleConfigs, Schedule},
    system::{Commands, Query, Res, ResMut, Single},
    world::World,
};
use control::InputAction;
use crystal::{Camera, ClipPlane, Ray, Transform};
use formation::Model;
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use glfw::{Action, Context, PWindow, WindowEvent};
use hunter::AssetLoader;
use image::{DynamicImage, imageops};
use nova::{
    Light, Material, Object, Portal, SceneDebugInfo, build_portal_draw_steps, calc_portals,
    render_portals,
};
use ogl33::{
    GL_BLEND, GL_CULL_FACE, GL_DEPTH_TEST, GL_FILL, GL_FRONT_AND_BACK, GL_LINE, GL_MULTISAMPLE,
    GL_ONE, glBlendFunc, glDisable, glEnable, glLineWidth, glPolygonMode,
};
use rand::{Rng, rng};
use rodio::{OutputStream, Sink};
use room_loader::{EntityPrefab, EntityProp, RoomPrefab};
use snow::{Framebuffer, ShaderProgram, Texture, TextureFilter, VAO};
use worldgen::{
    Absent, Breakable, DropOnBreak, Gravity, Grow, LightLink, ObjectLink, Pickup, PickupType,
    ProxBomb, RaycastCollider, RoomTrack, RoomTracker, Spatial, SpawnHandler, Spinner, Sylva,
    ensure_room_filled, spawn_in_room, spawn_room,
};
use yaml_rust::{Yaml, YamlLoader};

const LOOK_Y_SENS: f32 = 0.003;
const LOOK_X_SENS: f32 = 0.003;

const MESSAGE_RELEASE: &str = "System Failure (2025) - ";
const MESSAGE_FOCUS: &str = "System Failure (2025) - (Click to focus)";

const WORLD_LIGHT: Vec3 = Vec3::ZERO; // Vec3::new(0.3, 0.1, 0.3);

// TODO: Integrate:
// https://crates.io/crates/mlua
// https://crates.io/crates/imgui or https://crates.io/crates/egui
// https://crates.io/crates/gstreamer-gl
// Maybe https://crates.io/crates/wgpu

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

#[derive(Resource, Default)]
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
    main_volume: f32,
    music_volume: f32,
    sfx_volume: f32,
    mouse_sensitivity: f32,
}

#[derive(Resource)]
struct Time {
    start_time: f32,
    real_time: f32,
    game_time: f32,
    last_time: f32,
    dt: f32,
    time_scale: f32,
}

#[derive(Resource)]
struct ActionMap {
    action_map: control::ActionMap,
}

const SFX_POOL_SIZE: usize = 4;

struct SfxPool {
    pool: [Sink; SFX_POOL_SIZE],
    source: Vec<u8>,
    current_idx: usize,
}

impl SfxPool {
    fn new(stream: &OutputStream, source: Vec<u8>, volume: f32) -> Self {
        Self {
            pool: from_fn(|_| {
                let mut sink = rodio::Sink::connect_new(stream.mixer());
                sink.set_volume(volume);
                sink
            }),
            source,
            current_idx: 0,
        }
    }

    fn trigger(&mut self) {
        self.pool[self.current_idx].stop();
        self.pool[self.current_idx]
            .append(rodio::Decoder::new(Cursor::new(self.source.clone())).unwrap());
        self.current_idx = (self.current_idx + 1) % SFX_POOL_SIZE;
    }
}

#[derive(Resource)]
struct AudioLayers {
    stream: OutputStream,
    harp: Sink,
    pad: Sink,
    bass: Sink,
    drums: Sink,
    click_pool: SfxPool,
    gunshot_pool: SfxPool,
    pickup_pool: SfxPool,
}

#[derive(Component)]
struct Player {
    hrot: f32,
    vrot: f32,
    can_see_sky: bool,
    last_pos: Vec3,
    move_speed: f32,
    sprint_mod: f32,
    fire_pressed: bool,
}

impl Player {
    fn get_view(&self) -> Vec3 {
        let cam_forward = Vec3::new(-self.hrot.sin(), 0.0, -self.hrot.cos());
        Vec3::new(0.0, self.vrot.sin(), 0.0) + self.vrot.cos() * cam_forward
    }
}

#[derive(Component)]
struct PlayerStats {
    ammo: i32,
    cores: i32,
}

#[derive(Component)]
struct WeaponViewmodel {
    model: String,
    aim_transition: f32,
    recoil_transition: f32,
    recoil_velocity: f32,
}

#[derive(Resource)]
struct PortalWorld {
    phys_world: nova::World,
}

#[derive(Resource, Default)]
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

#[derive(Resource)]
struct Prefabs {
    prefabs: HashMap<String, EntityPrefab>,
}

#[derive(Resource, Default)]
struct BreakableTracker {
    breakables: Vec<Vec<Entity>>,
}

#[derive(Event)]
struct DamageEvent {
    amount: i32,
    target: Entity,
}

#[derive(Event)]
struct PickupEvent {
    pickup_type: PickupType,
}

const PLAYER_SPAWN_POS: Vec3 = Vec3::new(0.0, 110.0, -10.0);

fn main() {
    let spawn_logic = worldgen::set_up_spawnlogic();

    // Prefabs
    let mut prefabs = HashMap::new();

    // missed_light
    let mut properties = HashMap::new();
    properties
        .entry("radius".to_owned())
        .insert_entry(EntityProp::Scalar(10.0));
    properties
        .entry("strength".to_owned())
        .insert_entry(EntityProp::Scalar(4.0));
    properties
        .entry("red".to_owned())
        .insert_entry(EntityProp::Range((0.5, 1.0)));
    properties
        .entry("green".to_owned())
        .insert_entry(EntityProp::Range((0.0, 1.0)));
    properties
        .entry("blue".to_owned())
        .insert_entry(EntityProp::Range((0.0, 1.0)));
    prefabs
        .entry("missed_light".to_owned())
        .insert_entry(EntityPrefab {
            entity_type: "hit_light".to_owned(),
            name: "missed_light".to_owned(),
            position: Vec3::ZERO,
            properties,
        });

    // glowstick
    let mut properties = HashMap::new();
    properties
        .entry("radius".to_owned())
        .insert_entry(EntityProp::Scalar(30.0));
    properties
        .entry("strength".to_owned())
        .insert_entry(EntityProp::Scalar(1.0));
    properties
        .entry("red".to_owned())
        .insert_entry(EntityProp::Range((0.5, 1.0)));
    properties
        .entry("green".to_owned())
        .insert_entry(EntityProp::Range((0.0, 1.0)));
    properties
        .entry("blue".to_owned())
        .insert_entry(EntityProp::Range((0.0, 1.0)));
    prefabs
        .entry("glowstick".to_owned())
        .insert_entry(EntityPrefab {
            entity_type: "hit_light".to_owned(),
            name: "glowstick".to_owned(),
            position: Vec3::ZERO,
            properties,
        });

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
            main_volume: config["audio"]["volume"].as_f64().unwrap_or(1.0) as f32,
            music_volume: config["audio"]["music"].as_f64().unwrap_or(1.0) as f32,
            sfx_volume: config["audio"]["sfx"].as_f64().unwrap_or(1.0) as f32,
            mouse_sensitivity: config["mouse_sensitivity"].as_f64().unwrap_or(1.0) as f32,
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
        sink_harp.set_volume(config.main_volume * config.music_volume);
        sink_pad.set_volume(config.main_volume * config.music_volume);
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

        let mut sfx_click_file = File::open("assets/audio/Click1.wav").unwrap();
        let mut sfx_gunshot_file = File::open("assets/audio/Gunshot1.wav").unwrap();
        let mut sfx_pickup_file = File::open("assets/audio/Pickup1.wav").unwrap();

        let mut click_data = Vec::new();
        sfx_click_file.read_to_end(&mut click_data).unwrap();

        let mut gunshot_data = Vec::new();
        sfx_gunshot_file.read_to_end(&mut gunshot_data).unwrap();

        let mut pickup_data = Vec::new();
        sfx_pickup_file.read_to_end(&mut pickup_data).unwrap();

        AudioLayers {
            harp: sink_harp,
            pad: sink_pad,
            bass: sink_bass,
            drums: sink_drum,
            click_pool: SfxPool::new(
                &stream_handle,
                click_data,
                config.main_volume * config.sfx_volume,
            ),
            gunshot_pool: SfxPool::new(
                &stream_handle,
                gunshot_data,
                config.main_volume * config.sfx_volume,
            ),
            pickup_pool: SfxPool::new(
                &stream_handle,
                pickup_data,
                config.main_volume * config.sfx_volume,
            ),
            stream: stream_handle,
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
            &(clip_plane.position + -clip_plane.normal /* * clip_plane.position.length() */ * 0.01),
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
            0,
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
                    1,
                )
            },
            2,
        );
    }

    fn update_audio(time: Res<Time>, config: Res<Config>, audio_layers: Res<AudioLayers>) {
        let runtime = time.real_time - time.start_time;
        let intensity = -(runtime / 10.0).cos() * 0.5 + 0.5;
        let violence = (-(runtime / 30.0 - f32::consts::PI).cos() * 0.5 + 0.5) * intensity;
        audio_layers
            .bass
            .set_volume(intensity * config.main_volume * config.music_volume);
        audio_layers
            .drums
            .set_volume(violence * config.main_volume * config.music_volume);
    }

    fn update_time(mut time: ResMut<Time>) {
        time.dt = (time.real_time - time.last_time) * time.time_scale;
        time.game_time += time.dt;
        time.last_time = time.real_time;
    }

    fn update_player_move(
        mut player: Single<(&mut Player, &mut Spatial), Without<Absent>>,
        window_info: Res<WindowInfo>,
        action_map: Res<ActionMap>,
    ) {
        let cam_forward = Vec3::new(-player.0.hrot.sin(), 0.0, -player.0.hrot.cos());
        let cam_side = cam_forward.cross(Vec3::Y);
        let cam_view = Vec3::new(0.0, player.0.vrot.sin(), 0.0) + player.0.vrot.cos() * cam_forward;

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

        let move_vec =
            cam_side * input_vec.x /*+ Vec3::Y * input_vec.y*/ + cam_forward * input_vec.z;

        if let Some(move_vec) = move_vec.try_normalize() {
            //player.1.transform.position += move_vec * MOVE_SPEED * time.dt;
            let speed = if action_map
                .action_map
                .check_action(InputAction::Sprint, &window_info.window)
            {
                player.0.move_speed * player.0.sprint_mod
            } else {
                player.0.move_speed
            };
            let new_vel = Vec3::new(move_vec.x * speed, player.1.velocity.y, move_vec.z * speed);
            player.1.velocity = new_vel;
        }
    }

    fn handle_portal_cross(
        mut commands: Commands,
        mut player: Single<(&mut Player, &mut Spatial, &mut RoomTrack)>,
        mut phys_world: ResMut<PortalWorld>,
        mut room_trackers: ResMut<AttachmentTracker>,
        assets: Res<Assets>,
        spawn_logic: Res<SpawnLogic>,
    ) {
        let mut cam_forward = Vec3::new(-player.0.hrot.sin(), 0.0, -player.0.hrot.cos());
        let mut cam_side = cam_forward.cross(Vec3::Y);
        let mut cam_view =
            Vec3::new(0.0, player.0.vrot.sin(), 0.0) + player.0.vrot.cos() * cam_forward;
        let mut cam_up = cam_side.cross(cam_view);

        let last_pos = player.0.last_pos;
        // Handle physics
        for portal in &phys_world.phys_world.rooms[player.2.room_id].portals {
            let portal_quad = Portal::get_world_quad(&portal.transform, portal.size);
            if let Some(move_vec) = (player.1.transform.position - last_pos).try_normalize() {
                if Ray::new(last_pos - move_vec * 0.1, move_vec)
                    .unwrap()
                    .vs_quad(&portal_quad)
                    .is_some()
                {
                    if portal_quad.is_in_front(last_pos /*- move_vec * 0.1*/)
                        && !portal_quad
                            .is_in_front(player.1.transform.position /*+ move_vec * 0.1*/)
                    {
                        player.2.room_id = portal.target_room;
                        let target_portal = &phys_world.phys_world.rooms[portal.target_room]
                            .portals[portal.target_portal];
                        let portal_move = calc_portals(
                            &Transform {
                                position: player.1.transform.position,
                                rotation: Quat::IDENTITY,
                            },
                            &portal.transform,
                            &target_portal.transform,
                        );
                        player.1.transform.position = portal_move.position;
                        let rotated_axis = portal_move.rotation.mul_vec3(Vec3::X);
                        player.0.hrot -= rotated_axis.z.atan2(rotated_axis.x);

                        cam_forward = Vec3::new(-player.0.hrot.sin(), 0.0, -player.0.hrot.cos());
                        cam_side = cam_forward.cross(Vec3::Y);
                        cam_view = Vec3::new(0.0, player.0.vrot.sin(), 0.0)
                            + player.0.vrot.cos() * cam_forward;
                        cam_up = cam_side.cross(cam_view);

                        let mut rng = rand::rng();

                        let current_room_depth =
                            phys_world.phys_world.rooms[player.2.room_id].depth;

                        ensure_room_filled(
                            &mut room_trackers.spawned_rooms,
                            player.2.room_id,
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
                                    current_room_depth + 1,
                                )
                            },
                            2,
                        );
                        break;
                    }
                }
            }
        }
        player.0.last_pos = player.1.transform.position;
    }

    fn handle_window_events(
        mut window_info: ResMut<WindowInfo>,
        window_events: Res<WindowEvents>,
        action_map: Res<ActionMap>,
        config: Res<Config>,
        mut framebuffers: ResMut<Framebuffers>,
        mut cam: Single<&mut Player>,
    ) {
        for event in &window_events.events {
            match event {
                glfw::WindowEvent::CursorPos(x, y) => {
                    let cursor = Vec2::new(*x as f32, *y as f32);
                    if window_info.mouse_captured {
                        cam.hrot -= (cursor.x - window_info.last_cursor.x)
                            * LOOK_X_SENS
                            * config.mouse_sensitivity;
                        cam.vrot -= (cursor.y - window_info.last_cursor.y)
                            * LOOK_Y_SENS
                            * config.mouse_sensitivity;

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
                    _ => {
                        if !window_info.mouse_captured {
                            window_info.mouse_captured = true;
                            window_info
                                .window
                                .set_cursor_mode(glfw::CursorMode::Disabled);
                            window_info.window.set_title(&format!(
                                "{}({} to release)",
                                MESSAGE_RELEASE,
                                config.config["keyconfig"]["Unfocus"][0]
                                    .as_str()
                                    .unwrap_or("Unknown")
                            ));
                            cam.fire_pressed = true;
                        }
                    }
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

        if action_map
            .action_map
            .check_action(InputAction::Unfocus, &window_info.window)
        {
            window_info.mouse_captured = false;
            window_info.window.set_cursor_mode(glfw::CursorMode::Normal);
            window_info.window.set_title(MESSAGE_FOCUS);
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
                time.game_time.sin() * 0.2 + light.initial_strength;
        }
    }

    fn spinners(
        mut spinners: Query<(&mut Spinner, &mut Spatial, &ObjectLink)>,
        mut phys_world: ResMut<PortalWorld>,
        time: Res<Time>,
    ) {
        for (mut spinner, mut spatial, obj) in spinners.iter_mut() {
            spinner.angle += time.dt * spinner.rate;
            spatial.transform.rotation = Quat::from_rotation_y(spinner.angle);
            phys_world.phys_world.objects[obj.object_id]
                .transform
                .rotation = spatial.transform.rotation;
        }
    }

    fn handle_velocity(
        mut movers: Query<(
            &mut Spatial,
            Option<&ObjectLink>,
            Option<&LightLink>,
            Option<&RaycastCollider>,
            &RoomTrack,
        )>,
        mut phys_world: ResMut<PortalWorld>,
        time: Res<Time>,
    ) {
        for mut mover in movers.iter_mut() {
            let mut velocity = mover.0.velocity;
            let mut desired_vel = velocity * time.dt;

            if let Some(collider) = mover.3 {
                let down_cast = phys_world.phys_world.cast_ray(
                    mover.4.room_id,
                    Ray::new(
                        mover.0.transform.position + collider.ray_origin,
                        Vec3::NEG_Y,
                    )
                    .unwrap(),
                    None,
                    0.0,
                );

                if let Some(down_hit) = down_cast {
                    if down_hit.dist > 0.0
                        && desired_vel.y <= 0.0
                        && -desired_vel.y > down_hit.dist - collider.to_bottom
                    {
                        desired_vel.y = -(down_hit.dist - collider.to_bottom);
                        velocity.y = 0.0;
                    }
                }

                if let Some(horizontal_vel) = Vec3::new(velocity.x, 0.0, velocity.z).try_normalize()
                {
                    let side_cast = phys_world.phys_world.cast_ray(
                        mover.4.room_id,
                        Ray::new(
                            mover.0.transform.position + collider.ray_origin,
                            horizontal_vel,
                        )
                        .unwrap(),
                        None,
                        0.0,
                    );

                    if let Some(side_hit) = side_cast {
                        let desired_horizontal = Vec3::new(desired_vel.x, 0.0, desired_vel.z);
                        if desired_horizontal.length() > side_hit.dist - collider.to_sides {
                            desired_vel = desired_horizontal.normalize()
                                * (side_hit.dist - collider.to_sides)
                                + Vec3::Y * desired_vel.y;
                            velocity.x = 0.0;
                            velocity.z = 0.0;
                        }
                    }
                }
            }

            mover.0.transform.position += desired_vel;
            let drag = mover.0.drag.powf(time.dt);
            mover.0.velocity = Vec3::new(velocity.x * drag, velocity.y, velocity.z * drag); // TODO: Make generic (not specific to XZ plane)?

            if let Some(obj) = mover.1 {
                phys_world.phys_world.objects[obj.object_id]
                    .transform
                    .position = mover.0.transform.position;
            }

            // TODO: Add light initial offset
            /*if let Some(light) = mover.2 {
                phys_world.phys_world.lights[light.light_id].position = mover.0.transform.position;
            }*/
        }
    }

    fn handle_gravity(movers: Query<(&mut Spatial, &Gravity)>, time: Res<Time>) {
        for mut mover in movers {
            mover.0.velocity += mover.1.gravity * time.dt;
        }
    }

    fn handle_pickup(
        mut commands: Commands,
        player: Single<(&Player, &mut PlayerStats, &Spatial, &RoomTrack)>,
        pickups: Query<
            (
                &Pickup,
                &Spatial,
                Option<&ObjectLink>,
                Option<&LightLink>,
                Entity,
                &RoomTrack,
            ),
            Without<Absent>,
        >,
        mut phys_world: ResMut<PortalWorld>,
        mut pickup_writer: EventWriter<PickupEvent>,
        mut audio: ResMut<AudioLayers>,
    ) {
        for pickup in pickups {
            let obj_self = match pickup.2 {
                Some(obj) => nova::DistTarget::Object(obj.object_id),
                None => nova::DistTarget::Position(pickup.1.transform.position),
            };
            let dist_check = phys_world.phys_world.get_closest(
                obj_self,
                pickup.5.room_id,
                nova::DistTarget::Position(player.2.transform.position),
                player.3.room_id,
                true,
                0.001,
            );

            if let Some(dist_check) = dist_check {
                if dist_check.0 < pickup.0.range {
                    audio.pickup_pool.trigger();
                    pickup_writer.write(PickupEvent {
                        pickup_type: pickup.0.pickup_type,
                    });

                    if let Some(obj) = pickup.2 {
                        let obj = &mut phys_world.phys_world.objects[obj.object_id];
                        obj.visibile = false;
                        obj.tangible = false;
                    }
                    if let Some(light) = pickup.3 {
                        phys_world.phys_world.lights[light.light_id].visible = false;
                    }
                    commands.entity(pickup.4).insert(Absent);
                }
            }
        }
    }

    fn check_can_see_sky(
        mut players: Query<(&mut Player, &Spatial, &RoomTrack)>,
        phys_world: Res<PortalWorld>,
    ) {
        for mut player in players.iter_mut() {
            player.0.can_see_sky = phys_world
                .phys_world
                .cast_ray(
                    player.2.room_id,
                    Ray::new(player.1.transform.position, Vec3::Y).unwrap(),
                    None,
                    0.0,
                )
                .is_none();
        }
    }

    fn viewmodel_update(
        mut viewmodel_state: Single<&mut WeaponViewmodel>,
        player: Single<(&Player, Option<&Absent>)>,
        time: Res<Time>,
        window_info: Res<WindowInfo>,
    ) {
        let aim_speed = 7.0;

        if window_info
            .window
            .get_mouse_button(glfw::MouseButton::Button2)
            == Action::Press
            && player.1.is_none()
        {
            viewmodel_state.aim_transition += aim_speed * time.dt;
        } else {
            viewmodel_state.aim_transition -= aim_speed * time.dt;
        }
        viewmodel_state.aim_transition = viewmodel_state.aim_transition.clamp(0.0, 1.0);

        viewmodel_state.recoil_transition += viewmodel_state.recoil_velocity * time.dt;
        viewmodel_state.recoil_velocity -= 80.0 * time.dt;
        viewmodel_state.recoil_transition = viewmodel_state.recoil_transition.clamp(0.0, 1.0);
    }

    fn handle_fire(
        mut commands: Commands,
        mut player: Single<
            (
                &mut WeaponViewmodel,
                &mut PlayerStats,
                &mut Player,
                &Spatial,
                &RoomTrack,
            ),
            Without<Absent>,
        >,
        window_info: Res<WindowInfo>,
        mut phys_world: ResMut<PortalWorld>,
        assets: Res<Assets>,
        spawn_handlers: Res<SpawnLogic>,
        prefabs: Res<Prefabs>,
        breakable_tracker: Res<BreakableTracker>,
        mut damage_writer: EventWriter<DamageEvent>,
        mut audio: ResMut<AudioLayers>,
    ) {
        let is_fire_pressed = window_info
            .window
            .get_mouse_button(glfw::MouseButton::Button1)
            == Action::Press;
        if is_fire_pressed && !player.2.fire_pressed {
            if player.1.ammo > 0 {
                audio.gunshot_pool.trigger();
                player.0.recoil_velocity = 9.0;
                player.1.ammo -= 1;

                let gun_cast = phys_world.phys_world.cast_ray(
                    player.4.room_id,
                    Ray::new(player.3.transform.position, player.2.get_view()).unwrap(),
                    None,
                    0.0,
                );
                if let Some(gun_hit) = gun_cast {
                    let hit_obj = phys_world.phys_world.objects[gun_hit.hit_object].entity;
                    let hit_breakable = hit_obj.is_some_and(|entity| {
                        breakable_tracker
                            .breakables
                            .get(gun_hit.hit_room)
                            .is_some_and(|breakables| breakables.contains(&entity))
                    });

                    if hit_breakable {
                        damage_writer.write(DamageEvent {
                            amount: 1,
                            target: hit_obj.unwrap(),
                        });
                    } else {
                        let mut light = prefabs.prefabs.get("missed_light").cloned().unwrap();
                        light.position = gun_hit.hit_point + gun_hit.hit_normal;
                        spawn_in_room(
                            gun_hit.hit_room,
                            light,
                            &mut phys_world.phys_world,
                            &assets.models,
                            &mut commands,
                            &spawn_handlers.spawn_logic,
                        );
                    }
                }
            } else {
                audio.click_pool.trigger();
            }
        }
    }

    fn handle_glowstick(
        mut commands: Commands,
        player: Single<(
            &mut WeaponViewmodel,
            &mut PlayerStats,
            &mut Player,
            &Spatial,
            &RoomTrack,
        )>,
        window_info: Res<WindowInfo>,
        mut phys_world: ResMut<PortalWorld>,
        assets: Res<Assets>,
        spawn_handlers: Res<SpawnLogic>,
        prefabs: Res<Prefabs>,
    ) {
        let is_fire_pressed = window_info
            .window
            .get_mouse_button(glfw::MouseButton::Button3)
            == Action::Press;
        if is_fire_pressed && !player.2.fire_pressed {
            let gun_cast = phys_world.phys_world.cast_ray(
                player.4.room_id,
                Ray::new(player.3.transform.position, player.2.get_view()).unwrap(),
                None,
                0.0,
            );
            if let Some(gun_hit) = gun_cast {
                let mut light = prefabs.prefabs.get("glowstick").cloned().unwrap();
                light.position = gun_hit.hit_point + gun_hit.hit_normal;
                spawn_in_room(
                    gun_hit.hit_room,
                    light,
                    &mut phys_world.phys_world,
                    &assets.models,
                    &mut commands,
                    &spawn_handlers.spawn_logic,
                );
            }
        }
    }

    fn handle_fire_release(
        mut player: Single<(
            &mut WeaponViewmodel,
            &mut PlayerStats,
            &mut Player,
            &Spatial,
        )>,
        window_info: Res<WindowInfo>,
    ) {
        let button_1 = window_info
            .window
            .get_mouse_button(glfw::MouseButton::Button1)
            == Action::Press;
        let button_3 = window_info
            .window
            .get_mouse_button(glfw::MouseButton::Button3)
            == Action::Press;
        player.2.fire_pressed = button_1 || button_3;
    }

    fn handle_sylva_score(
        mut player: Single<(&Player, &Spatial, &mut PlayerStats, &RoomTrack)>,
        mut sylva: Single<(&mut Sylva, &Spatial, &ObjectLink, &RoomTrack)>,
        phys_world: Res<PortalWorld>,
        time: Res<Time>,
        mut audio: ResMut<AudioLayers>,
    ) {
        sylva.0.dropoff_cooldown = (sylva.0.dropoff_cooldown - time.dt).max(0.0);
        if player.2.cores > 0 && sylva.0.needed > 0 {
            let dist_check = phys_world.phys_world.get_closest(
                nova::DistTarget::Position(player.1.transform.position),
                player.3.room_id,
                nova::DistTarget::Object(sylva.2.object_id),
                sylva.3.room_id,
                false,
                0.0,
            );

            if let Some(dist_check) = dist_check {
                if dist_check.0 < sylva.0.dropoff_range && sylva.0.dropoff_cooldown == 0.0 {
                    audio.click_pool.trigger();
                    player.2.cores -= 1;
                    sylva.0.needed -= 1;
                    sylva.0.dropoff_cooldown = sylva.0.dropoff_rate;
                }
            }
        }
    }

    fn handle_sylva_complete(
        mut commands: Commands,
        mut sylva: Single<(&mut Sylva, &Spatial, &ObjectLink, &RoomTrack)>,
        mut phys_world: ResMut<PortalWorld>,
        assets: Res<Assets>,
        spawn_handlers: Res<SpawnLogic>,
    ) {
        if !sylva.0.done && sylva.0.needed == 0 {
            let mut rng = rand::rng();
            for _i in 0..sylva.0.spawn_count {
                let delta = Quat::from_rotation_y(rng.random_range(0.0..(PI * 2.0)))
                    .mul_vec3(Vec3::X * rng.random_range(sylva.0.spawn_range.clone()));
                let prefab = EntityPrefab {
                    name: "sylva_tree".to_owned(),
                    entity_type: sylva.0.spawn_type.clone(),
                    position: sylva.1.transform.position + delta + sylva.0.spawn_offset,
                    properties: HashMap::new(),
                };
                spawn_in_room(
                    sylva.3.room_id,
                    prefab,
                    &mut phys_world.phys_world,
                    &assets.models,
                    &mut commands,
                    &spawn_handlers.spawn_logic,
                );
            }
            sylva.0.done = true;
        }
    }

    fn update_breakable_tracker(
        added: Query<(Entity, &RoomTrack), Added<Breakable>>,
        moved: Query<(Entity, &Spatial, &RoomTrack), (With<Breakable>, Changed<RoomTrack>)>,
        mut breakable_tracker: ResMut<BreakableTracker>,
        phys_world: Res<PortalWorld>,
    ) {
        for _i in 0..(phys_world.phys_world.rooms.len() - breakable_tracker.breakables.len()) {
            breakable_tracker.breakables.push(Vec::new());
        }
        for tracker in added {
            // TODO: Is this check necessary?
            if !breakable_tracker.breakables[tracker.1.room_id].contains(&tracker.0) {
                breakable_tracker.breakables[tracker.1.room_id].push(tracker.0);
            }
        }
        for tracker in moved {
            breakable_tracker.breakables[tracker.1.last_room_id].retain(|el| *el != tracker.0);
            // TODO: Is this check necessary?
            if !breakable_tracker.breakables[tracker.2.room_id].contains(&tracker.0) {
                breakable_tracker.breakables[tracker.2.room_id].push(tracker.0);
            }
        }
    }

    fn update_last_rooms(mut room_tracks: Query<(&mut Spatial, &RoomTrack)>) {
        for mut tracker in room_tracks.iter_mut() {
            tracker.0.last_room_id = tracker.1.room_id;
        }
    }

    fn handle_damage(
        mut damage_events: EventReader<DamageEvent>,
        mut breakables: Query<(
            &mut Breakable,
            Option<&ObjectLink>,
            Option<&LightLink>,
            Option<&DropOnBreak>,
        )>,
        mut commands: Commands,
        mut phys_world: ResMut<PortalWorld>,
        mut pickup_writer: EventWriter<PickupEvent>,
    ) {
        for event in damage_events.read() {
            if let Ok(mut breakable) = breakables.get_mut(event.target) {
                breakable.0.health = (breakable.0.health - event.amount).max(0);
                if breakable.0.health == 0 {
                    if let Some(obj) = breakable.1 {
                        let obj = &mut phys_world.phys_world.objects[obj.object_id];
                        obj.visibile = false;
                        obj.tangible = false;
                    }
                    if let Some(light) = breakable.2 {
                        phys_world.phys_world.lights[light.light_id].visible = false;
                    }
                    commands.entity(event.target).insert(Absent);

                    if let Some(dropper) = breakable.3 {
                        pickup_writer.write(PickupEvent {
                            pickup_type: dropper.pickup_type,
                        });
                    }
                }
            }
        }
    }

    fn handle_pickups(
        mut pickup_reader: EventReader<PickupEvent>,
        mut player: Single<&mut PlayerStats, With<Player>>,
    ) {
        for event in pickup_reader.read() {
            match event.pickup_type {
                PickupType::Ammo(amount) => player.ammo += amount,
                PickupType::Core => player.cores += 1,
            }
        }
    }

    fn handle_grow(
        mut growers: Query<(&mut Grow, &Spatial, &ObjectLink)>,
        mut phys_world: ResMut<PortalWorld>,
        time: Res<Time>,
    ) {
        for mut grower in growers.iter_mut() {
            let obj = &mut phys_world.phys_world.objects[grower.2.object_id];

            let anim = ((grower.0.progress - grower.0.delay) / grower.0.duration).clamp(0.0, 1.0);
            obj.scale = Vec3::splat(grower.0.scale * anim);

            grower.0.progress += time.dt;
        }
    }

    fn handle_proxbombs(
        mut commands: Commands,
        mut proxbombs: Query<
            (
                &mut ProxBomb,
                &Spatial,
                &RoomTrack,
                &mut Spinner,
                &ObjectLink,
                &LightLink,
                Entity,
            ),
            Without<Absent>,
        >,
        player: Single<(&Player, &Spatial, &RoomTrack, Entity)>,
        mut phys_world: ResMut<PortalWorld>,
        time: Res<Time>,
        mut damage_writer: EventWriter<DamageEvent>,
        mut audio: ResMut<AudioLayers>,
    ) {
        for mut prox in proxbombs.iter_mut() {
            prox.3.rate = prox.0.agro / prox.0.agro_time * (prox.0.speedup / 180.0 * PI);

            let light = &mut phys_world.phys_world.lights[prox.5.light_id];
            if prox.0.agro < prox.0.agro_threshold {
                light.radius = 5.0 + prox.0.agro / prox.0.agro_threshold * prox.0.agro_range;
                light.strength = 3.0;
                light.color = prox.5.initial_color;
            } else {
                light.color = Vec3::ONE;
                light.strength = 3.0
                    + (prox.0.agro - prox.0.agro_threshold)
                        / (prox.0.agro_time - prox.0.agro_threshold)
                        * 12.0;
            }

            let dist_check = phys_world.phys_world.get_closest(
                nova::DistTarget::Position(player.1.transform.position),
                player.2.room_id,
                nova::DistTarget::ObjectOffset(prox.4.object_id, Vec3::Y),
                prox.2.room_id,
                true,
                0.1,
            );

            let in_range = dist_check.is_some_and(|dist_check| dist_check.0 <= prox.0.agro_range);

            if prox.0.agro >= prox.0.agro_time {
                audio.gunshot_pool.trigger();
                commands.entity(prox.6).insert(Absent);
                if in_range {
                    damage_writer.write(DamageEvent {
                        amount: 1,
                        target: player.3,
                    });
                } else {
                    let light = &mut phys_world.phys_world.lights[prox.5.light_id];
                    light.visible = false;
                    let object = &mut phys_world.phys_world.objects[prox.4.object_id];
                    object.visibile = false;
                    object.tangible = false;
                }
            } else if in_range {
                prox.0.agro += time.dt;
            } else {
                prox.0.agro = (prox.0.agro
                    + if prox.0.agro < prox.0.agro_threshold {
                        -time.dt
                    } else {
                        time.dt
                    })
                .max(0.0);
            }
        }
    }

    fn handle_freefall(mut player: Single<(&mut Spatial, &mut RoomTrack), With<Player>>) {
        if player.0.transform.position.y < -100.0 {
            player.0.transform.position = PLAYER_SPAWN_POS;
            player.1.room_id = 0;
        }
    }

    fn handle_player_die(_player: Single<&Player, Added<Absent>>, mut time: ResMut<Time>) {
        time.time_scale = 0.05;
    }

    fn handle_restart(
        mut commands: Commands,
        mut player: Single<(
            &mut Breakable,
            &mut PlayerStats,
            &mut Spatial,
            &mut RoomTrack,
            Entity,
            Option<&Absent>,
            &mut Player,
        )>,
        others: Query<Entity, (With<RoomTrack>, Without<Player>)>,
        mut phys_world: ResMut<PortalWorld>,
        mut breakables: ResMut<BreakableTracker>,
        mut room_trackers: ResMut<AttachmentTracker>,
        actions: Res<ActionMap>,
        window: Res<WindowInfo>,
        mut time: ResMut<Time>,
        assets: Res<Assets>,
        spawn_logic: Res<SpawnLogic>,
    ) {
        if player.5.is_some()
            && actions
                .action_map
                .check_action(InputAction::Restart, &window.window)
        {
            // TODO: Handle this better
            player.0.health = 1;
            player.1.ammo = 10;
            player.1.cores = 0;
            player.2.velocity = Vec3::ZERO;
            player.2.transform.position = PLAYER_SPAWN_POS;
            player.2.last_room_id = 0;
            player.3.room_id = 0;
            player.6.last_pos = PLAYER_SPAWN_POS;
            player.6.hrot = PI;
            player.6.vrot = 0.0;
            commands.entity(player.4).remove::<Absent>();
            time.time_scale = 1.0;
            for other in others {
                commands.entity(other).despawn();
            }
            phys_world.phys_world.lights.clear();
            phys_world.phys_world.objects.clear();
            phys_world.phys_world.rooms.clear();
            breakables.breakables.clear();
            room_trackers.spawned_rooms.clear();

            setup(commands, phys_world, room_trackers, assets, spawn_logic);
        }
    }

    let mut world = World::new();

    let time = glfw.get_time() as f32;
    world.insert_resource(Time {
        real_time: time,
        game_time: 0.0,
        start_time: time,
        last_time: time,
        dt: 0.0,
        time_scale: 1.0,
    });
    world.insert_resource(ActionMap {
        action_map: control::ActionMap::new(&config.config["keyconfig"]).unwrap(),
    });
    world.insert_resource(config);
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
    world.insert_resource(WindowEvents::default());
    world.insert_resource(PortalWorld {
        phys_world: nova::World::new(),
    });
    world.insert_resource(DebugInfo {
        debug_state: 0,
        was_debug_pressed: false,
    });
    world.insert_resource(AttachmentTracker::default());
    world.insert_resource(SpawnLogic { spawn_logic });
    world.insert_resource(Prefabs { prefabs });
    world.insert_resource(BreakableTracker::default());

    EventRegistry::register_event::<DamageEvent>(&mut world);
    EventRegistry::register_event::<PickupEvent>(&mut world);

    //world.spawn(Score { score: 0.0 });

    let camera_ent = world
        .spawn((
            Player {
                hrot: PI,
                vrot: 0.0,
                can_see_sky: false,
                last_pos: PLAYER_SPAWN_POS,
                move_speed: 16.0,
                sprint_mod: 15.0 / 9.0,
                fire_pressed: false,
            },
            Spatial::new(0, PLAYER_SPAWN_POS),
            RoomTrack { room_id: 0 },
            RaycastCollider {
                ray_origin: Vec3::Y * -2.0,
                to_bottom: 2.0,
                to_sides: 1.0,
            },
            Gravity {
                gravity: Vec3::NEG_Y * 20.0,
            },
            PlayerStats { ammo: 10, cores: 0 },
            WeaponViewmodel {
                model: String::from("revenge"),
                aim_transition: 0.0,
                recoil_transition: 0.0,
                recoil_velocity: 0.0,
            },
            Breakable { health: 1 },
        ))
        .id();

    let mut init_sched = Schedule::default();
    let mut pre_input_sched = Schedule::default();
    let mut schedule = Schedule::default();

    init_sched.add_systems(setup);
    pre_input_sched.add_systems(update_time);
    schedule.add_systems((
        handle_restart,
        handle_debug_update,
        spinners,
        handle_grow,
        check_can_see_sky,
        update_audio,
        viewmodel_update.after(handle_fire_release),
        handle_freefall
            .after(handle_velocity)
            .before(update_last_rooms),
        handle_player_die.after(handle_damage),
        (update_breakable_tracker, update_last_rooms).chain(),
        (
            update_player_move,
            handle_gravity,
            handle_velocity,
            handle_pickup,
            handle_portal_cross,
            handle_pickups,
            handle_sylva_score,
            handle_sylva_complete,
        )
            .chain()
            .after(spinners)
            .after(update_breakable_tracker)
            .before(update_last_rooms),
        (
            handle_window_events,
            handle_fire,
            handle_glowstick,
            handle_fire_release,
            handle_proxbombs,
            handle_damage,
        )
            .chain()
            .after(update_breakable_tracker),
    ));

    init_sched.run(&mut world);

    let mut is_odd_frame = false;

    while !world
        .get_resource::<WindowInfo>()
        .unwrap()
        .window
        .should_close()
    {
        let mut time = world.get_resource_mut::<Time>().unwrap();
        time.real_time = glfw.get_time() as f32;

        pre_input_sched.run(&mut world);

        glfw.poll_events();
        let mut window_events = world.get_resource_mut::<WindowEvents>().unwrap();
        window_events.events.clear();
        for (_, event) in glfw::flush_messages(&events) {
            window_events.events.push(event);
        }

        schedule.run(&mut world);

        // Render scene

        let sylva = world.query::<&Sylva>().single(&world).unwrap();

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
        let player_spatial = world.entity(camera_ent).get::<Spatial>().unwrap();
        let player_room = world.entity(camera_ent).get::<RoomTrack>().unwrap();
        let player_stats = world.entity(camera_ent).get::<PlayerStats>().unwrap();
        let player_weapon = world.entity(camera_ent).get::<WeaponViewmodel>().unwrap();
        let player_dead = world.entity(camera_ent).get::<Absent>().is_some();

        // TODO: Duplicated code
        let cam_forward = Vec3::new(-cam.hrot.sin(), 0.0, -cam.hrot.cos());
        let cam_side = cam_forward.cross(Vec3::Y);
        let cam_view = Vec3::new(0.0, cam.vrot.sin(), 0.0) + cam.vrot.cos() * cam_forward;
        let cam_up = cam_side.cross(cam_view);
        // End duplicated code

        let camera = Camera {
            position: player_spatial.transform.position,
            view: cam_view,
            up: cam_up,
            aspect_ratio: window_width as f32 / window_height as f32,
            fov: f32::consts::PI / 3.0,
            near: 0.02,
            far: 1000.0,
        };

        let assets = world.get_resource::<Assets>().unwrap();
        let config = world.get_resource::<Config>().unwrap();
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
        let ui_program = &assets.shaders["ui_program"];
        let sprite_program = &assets.shaders["sprite_program"];

        let white_pixel_texture = &assets.textures["Pixel"];
        let font_texture = &assets.textures["Font"];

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
            player_room.room_id,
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

        // Render weapon viewmodel

        snow::clear(false, true, false);
        let weapon_offset = (1.0 - player_weapon.aim_transition) * Vec3::new(-0.45, -0.73, 1.2)
            + (player_weapon.aim_transition) * Vec3::new(0.0, -0.63, 0.7)
            + Vec3::new(0.0, 0.0, -0.6) * player_weapon.recoil_transition;

        let to_player_mat =
            Mat3::from_cols(cam_side, cam_up, -cam_view) * Mat3::from_rotation_y(PI);

        let transform = Mat4::from_translation(
            player_spatial.transform.position + to_player_mat * weapon_offset,
        ) * Mat4::from_mat3(to_player_mat)
            * Mat4::from_rotation_y(-PI / 2.0)
            * Mat4::from_rotation_z(5.0 / 180.0 * PI * player_weapon.recoil_transition)
            * Mat4::from_scale(Vec3::splat(3.0));
        let weapon_model = &assets.models[player_weapon.model.as_str()];

        (main_program_common)(
            camera.get_view(),
            camera.get_projection(),
            ClipPlane {
                position: Vec3::NEG_Y * 1000.0,
                normal: Vec3::Y,
            },
            program,
        );
        program.set_mat4("transform", &transform);
        program.set_vec3("objColor", &Vec3::ONE);
        program.set_vec3("emitColor", &Vec3::ZERO);
        weapon_model.bind_and_draw();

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
                    if !light.visible {
                        continue;
                    }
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

                let is_under_sky = cam.can_see_sky;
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
                rain_program.set_float("angle", look_up_percent.abs());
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

            // Draw UI elements
            unsafe {
                glDisable(GL_DEPTH_TEST);
                glDisable(GL_CULL_FACE);
            }

            let ui_scale_mat = Mat4::from_scale(Vec3::new(0.04, 1.0, 0.04));

            white_pixel_texture.bind_to_slot(0).expect("Bad slot");
            ui_program.use_program();
            ui_program.set_float("aspect", window_width as f32 / window_height as f32);
            ui_program.set_float("scale", 1.0);

            let ui_charge = &assets.models["charge_bolt"];
            let ui_shadow = &assets.models["shadow"];
            let ui_sylva = &assets.models["sylva"];
            //ui_sylva.bind_and_draw();

            const ORIGINAL_ASPECT: f32 = 2.0;

            let side_anchor =
                (window_info.width as f32 / window_info.height as f32) - 0.06 * ORIGINAL_ASPECT;

            ui_charge.bind();
            for i in 0..player_stats.ammo {
                let row = (i / 32) as f32;
                let transform = Mat4::from_translation(Vec3::new(
                    -side_anchor
                        + (0.05 * ((i % 32) as f32) + 0.025 * (row % 2.0)) * ORIGINAL_ASPECT,
                    0.0,
                    -0.9 + 0.075 * row,
                )) * ui_scale_mat
                    * Mat4::from_rotation_x(PI / 2.0);
                ui_program.set_mat4("transform", &transform);
                ui_charge.draw();
            }

            ui_shadow.bind();
            for i in 0..player_stats.cores {
                let row = (i / 20) as f32;
                let transform = Mat4::from_translation(Vec3::new(
                    -side_anchor
                        + (0.06 * ((i % 20) as f32) + 0.025 * (row % 2.0)) * ORIGINAL_ASPECT,
                    -1.08,
                    0.9 - 0.075 * row,
                )) * Mat4::from_rotation_y(PI)
                    * ui_scale_mat
                    * Mat4::from_scale(Vec3::splat(2.0))
                    * Mat4::from_scale(Vec3::new(1.0, 0.25, 1.0));
                ui_program.set_mat4("transform", &transform);
                ui_shadow.draw();
            }

            ui_sylva.bind();
            for i in 0..sylva.needed {
                let row = (i / 4) as f32;
                let transform = Mat4::from_translation(Vec3::new(
                    side_anchor
                        + (-0.06 * ((i % 4) as f32) + -0.030 * (row % 2.0)) * ORIGINAL_ASPECT,
                    0.0,
                    0.9 - 0.075 * row,
                )) * Mat4::from_rotation_y(PI / 10.0)
                    * ui_scale_mat
                    * Mat4::from_scale(Vec3::new(2.0, 0.1, 2.0));
                ui_program.set_mat4("transform", &transform);
                ui_sylva.draw();
            }

            let draw_text = |text: &str, size, origin| {
                let text_width = text.len() as f32 * size;
                for (i, c) in text.chars().enumerate() {
                    sprite_program.set_int("tile", c as i32);
                    let transform = Mat4::from_translation(
                        origin
                            + Vec3::new(
                                i as f32 * size - (text_width / 2.0) + (size / 2.0),
                                0.0,
                                0.0,
                            ),
                    ) * Mat4::from_scale(Vec3::new(size / 2.0, 1.0, size / 2.0));
                    sprite_program.set_mat4("transform", &transform);
                    plane.draw();
                }
            };

            if player_dead {
                font_texture.bind_to_slot(0).expect("Bad slot");
                sprite_program.use_program();
                sprite_program.set_float("aspect", window_width as f32 / window_height as f32);
                sprite_program.set_int("spritesheet", 0);
                sprite_program.set_vec3("color", &(Vec3::new(0.475, 0.02, 0.02) * 1.5));
                sprite_program.set_float("scale", 1.0);
                plane.bind();
                draw_text("GAME", 0.2, Vec3::new(0.0, 0.0, -0.2));
                draw_text("OVER!", 0.2, Vec3::new(0.05, 0.0, 0.05));
                draw_text(
                    &format!("Press \"{}\" to restart.", "R"),
                    0.1,
                    Vec3::new(0.0, 0.0, 0.25),
                );
            }

            unsafe {
                glEnable(GL_CULL_FACE);
                glEnable(GL_DEPTH_TEST);
            }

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
