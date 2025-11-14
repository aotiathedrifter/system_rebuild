use std::{collections::HashMap, f32::consts::PI, ops::Range};

use bevy_ecs::{component::Component, system::Commands};
use glam::{Quat, Vec2, Vec3};
use rand::{Rng, rng, rngs::ThreadRng};

use crate::{
    crystal::{AABB, Transform},
    formation::Model,
    nova::{Light, Material, Object, Room},
    room_loader::{EntityPrefab, RoomPrefab},
};

pub type SpawnHandler = dyn Fn(
        &mut Vec<usize>,
        &mut Vec<usize>,
        &mut crate::nova::World,
        &EntityPrefab,
        usize,
        &mut ThreadRng,
        &HashMap<String, Model>,
        &mut Commands,
    ) + Sync
    + Send;

const LIGHT_STRENGTH_MULT: f32 = 2.0;
const LIGHT_RADIUS_MULT: f32 = 1.5;

#[derive(Clone)]
pub enum PortalTracker {
    Open { transform: Transform, size: Vec2 },
    Connected { portal_id: usize },
}

pub struct RoomTracker {
    pub room_id: usize,
    pub attachments: Vec<PortalTracker>,
}

#[derive(Component)]
pub struct Spatial {
    pub transform: Transform,
    pub scale: Vec3,
    pub velocity: Vec3,
    pub mass: f32,
    pub drag: f32,
    pub last_room_id: usize,
}

impl Spatial {
    pub fn new(room_id: usize, position: Vec3) -> Self {
        Self {
            last_room_id: room_id,
            transform: Transform {
                position,
                rotation: Quat::IDENTITY,
            },
            scale: Vec3::ONE,
            velocity: Vec3::ZERO,
            mass: 1.0,
            drag: 0.0005,
        }
    }
    pub fn new_from_transform(room_id: usize, transform: Transform, scale: Vec3) -> Self {
        Self {
            last_room_id: room_id,
            transform,
            scale,
            mass: 1.0,
            velocity: Vec3::ZERO,
            drag: 0.0005,
        }
    }
}

#[derive(Component)]
pub struct RoomTrack {
    pub room_id: usize,
}

#[derive(Component)]
pub struct ObjectLink {
    pub object_id: usize,
}

#[derive(Component)]
pub struct LightLink {
    pub light_id: usize,
    pub initial_color: Vec3,
    pub initial_strength: f32,
    pub initial_radius: f32,
}

impl LightLink {
    fn from_light(light_id: usize, light: &Light) -> Self {
        Self {
            light_id,
            initial_color: light.color,
            initial_strength: light.strength,
            initial_radius: light.radius,
        }
    }
}

#[derive(Component)]
pub struct Spinner {
    pub angle: f32,
    pub rate: f32,
}

#[derive(Component)]
pub struct RaycastCollider {
    pub ray_origin: Vec3,
    pub to_bottom: f32,
    pub to_sides: f32,
}

#[derive(Component)]
pub struct Gravity {
    pub gravity: Vec3,
}

#[derive(Clone, Copy)]
pub enum PickupType {
    Ammo(i32),
    Core,
}

#[derive(Component)]
pub struct Pickup {
    pub range: f32,
    pub pickup_type: PickupType,
}

#[derive(Component)]
pub struct DropOnBreak {
    pub pickup_type: PickupType,
}

#[derive(Component)]
pub struct Breakable {
    pub health: i32,
}

#[derive(Component)]
pub struct Absent;

#[derive(Component)]
pub struct Sylva {
    pub dropoff_range: f32,
    pub needed: i32,
    pub spawn_range: Range<f32>,
    pub spawn_type: String,
    pub spawn_count: i32,
    pub spawn_offset: Vec3,
    pub dropoff_cooldown: f32,
    pub dropoff_rate: f32,
    pub done: bool,
}

#[derive(Component)]
pub struct Grow {
    pub scale: f32,
    pub duration: f32,
    pub delay: f32,
    pub progress: f32,
}

#[derive(Component)]
pub struct ProxBomb {
    pub agro: f32,
    pub agro_range: f32,
    pub agro_time: f32,
    pub agro_threshold: f32,
    pub speedup: f32,
}

pub fn spawn_room<'a>(
    room_def: &RoomPrefab,
    phys_world: &mut crate::nova::World,
    models: &'a HashMap<String, Model>,
    commands: &mut Commands,
    spawn_handlers: &HashMap<String, Box<SpawnHandler>>,
    depth: i32,
) -> RoomTracker {
    let room_id = phys_world.add_room(Room {
        callback_id: 0,
        bounds: AABB::new(Vec3::ZERO, Vec3::ZERO),
        objects: Vec::new(),
        lights: Vec::new(),
        portals: Vec::new(),
        depth,
    });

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
        tangible: true,
        entity: None,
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
                    room_id,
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

    let room = &mut phys_world.rooms[room_id];
    room.bounds = aabb;
    room.objects.append(&mut objects);
    room.lights.append(&mut lights);

    RoomTracker {
        room_id,
        attachments,
    }
}

pub fn spawn_in_room(
    room: usize,
    prefab: EntityPrefab,
    phys_world: &mut crate::nova::World,
    models: &HashMap<String, Model>,
    commands: &mut Commands,
    spawn_handlers: &HashMap<String, Box<SpawnHandler>>,
) {
    let mut lights = Vec::new();
    let mut objects = Vec::new();

    let mut rng = rng();

    let chance = get_rand(&prefab.properties.get("chance"), &mut rng).unwrap_or(1.0);
    if rng.random_range(0.0..=1.0) <= chance {
        if let Some(handler) = spawn_handlers.get(&prefab.entity_type) {
            (handler)(
                &mut objects,
                &mut lights,
                phys_world,
                &prefab,
                room,
                &mut rng,
                models,
                commands,
            );
        }
    }

    phys_world.rooms[room].lights.append(&mut lights);
    phys_world.rooms[room].objects.append(&mut objects);
}

pub fn ensure_room_filled<'a, 'b>(
    spawned_rooms: &mut Vec<RoomTracker>,
    room_id: usize,
    rng: &mut ThreadRng,
    phys_world: &'b mut crate::nova::World,
    spawnable_rooms: &Vec<String>,
    room_map: &'a HashMap<String, RoomPrefab>,
    spawn_room: &'b mut dyn FnMut(&RoomPrefab, &mut crate::nova::World) -> RoomTracker,
    depth: i32,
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

                if depth > 1 {
                    ensure_room_filled(
                        spawned_rooms,
                        new_room_id,
                        rng,
                        phys_world,
                        spawnable_rooms,
                        room_map,
                        spawn_room,
                        depth - 1,
                    );
                }
            }
            PortalTracker::Connected { portal_id } => {
                if depth > 1 {
                    ensure_room_filled(
                        spawned_rooms,
                        phys_world.rooms[room_id].portals[portal_id].target_room,
                        rng,
                        phys_world,
                        spawnable_rooms,
                        room_map,
                        spawn_room,
                        depth - 1,
                    );
                }
            }
        }
    }
}

fn get_rand(prop: &Option<&crate::room_loader::EntityProp>, rng: &mut ThreadRng) -> Option<f32> {
    match prop {
        Some(prop) => match prop {
            crate::room_loader::EntityProp::Scalar(val) => Some(*val),
            crate::room_loader::EntityProp::Range(range) => {
                Some(rng.random_range(range.0..range.1))
            }
            _ => None,
        },
        None => None,
    }
}

const ROOM_DECAY_DEPTH_START: i32 = 3;
const ROOM_DECAY_DEPTH_STEPS: f32 = 5.0;

pub fn set_up_spawnlogic() -> HashMap<String, Box<SpawnHandler>> {
    let mut spawn_logic: HashMap<String, Box<SpawnHandler>> = HashMap::new();

    spawn_logic.entry("light".to_owned()).insert_entry(Box::new(
        |_objects, lights, phys_world, entity, room_id, rng, _models, commands| {
            let depth = phys_world.rooms[room_id].depth;
            let light_decay = if depth <= ROOM_DECAY_DEPTH_START {
                1.0
            } else {
                1.0 - (depth - ROOM_DECAY_DEPTH_START) as f32 / ROOM_DECAY_DEPTH_STEPS
            };
            let radius = get_rand(&entity.properties.get("radius"), rng).unwrap_or(1.0);
            let strength = get_rand(&entity.properties.get("strength"), rng).unwrap_or(1.0);
            let red = get_rand(&entity.properties.get("red"), rng).unwrap_or(1.0);
            let green = get_rand(&entity.properties.get("green"), rng).unwrap_or(1.0);
            let blue = get_rand(&entity.properties.get("blue"), rng).unwrap_or(1.0);
            let color = Vec3::new(red, green, blue);
            let light = Light {
                position: entity.position,
                callback_id: 0,
                color,
                radius: radius * LIGHT_RADIUS_MULT,
                strength: strength * LIGHT_STRENGTH_MULT * light_decay,
                visible: true,
            };
            let light_id = phys_world.add_light(light.clone());
            commands.spawn((
                LightLink::from_light(light_id, &light),
                Spatial::new(room_id, entity.position),
                RoomTrack { room_id },
            ));
            lights.push(light_id);
        },
    ));

    spawn_logic
        .entry("hit_light".to_owned())
        .insert_entry(Box::new(
            |_objects, lights, phys_world, entity, room_id, rng, _models, commands| {
                let radius = get_rand(&entity.properties.get("radius"), rng).unwrap_or(1.0);
                let strength = get_rand(&entity.properties.get("strength"), rng).unwrap_or(1.0);
                let red = get_rand(&entity.properties.get("red"), rng).unwrap_or(1.0);
                let green = get_rand(&entity.properties.get("green"), rng).unwrap_or(1.0);
                let blue = get_rand(&entity.properties.get("blue"), rng).unwrap_or(1.0);
                let color = Vec3::new(red, green, blue);
                let light = Light {
                    position: entity.position,
                    callback_id: 0,
                    color,
                    radius: radius * LIGHT_RADIUS_MULT,
                    strength: strength * LIGHT_STRENGTH_MULT,
                    visible: true,
                };
                let light_id = phys_world.add_light(light.clone());
                commands.spawn((
                    LightLink::from_light(light_id, &light),
                    Spatial::new(room_id, entity.position),
                    RoomTrack { room_id },
                ));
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
                    tangible: true,
                    entity: None,
                });
                let light = Light {
                    position: entity.position + Vec3::Y * 2.0,
                    callback_id: 0,
                    color: Vec3::new(0.9, 0.2, 0.2),
                    radius: 12.0,
                    strength: 2.0,
                    visible: true,
                };
                let light_id = phys_world.add_light(light.clone());

                phys_world.objects[object_id].entity = Some(
                    commands
                        .spawn((
                            Spatial::new_from_transform(room_id, transform, scale),
                            RoomTrack { room_id },
                            ObjectLink { object_id },
                            LightLink::from_light(light_id, &light),
                            Spinner {
                                angle: 0.0,
                                rate: 20.0 / 180.0 * PI,
                            },
                            Breakable { health: 1 },
                            DropOnBreak {
                                pickup_type: PickupType::Core,
                            },
                            ProxBomb {
                                agro: 0.0,
                                agro_range: 15.0,
                                agro_threshold: 2.0,
                                agro_time: 4.0,
                                speedup: 1000.0,
                            },
                        ))
                        .id(),
                );
                objects.push(object_id);
                lights.push(light_id);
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
                    tangible: false,
                    entity: None,
                });
                let light = Light {
                    position: entity.position + Vec3::Y,
                    callback_id: 0,
                    color: Vec3::new(0.0, 0.8, 0.476),
                    radius: 3.0,
                    strength: 1.0,
                    visible: true,
                };
                let light_id = phys_world.add_light(light.clone());
                phys_world.objects[object_id].entity = Some(
                    commands
                        .spawn((
                            Spatial::new_from_transform(room_id, transform, scale),
                            RoomTrack { room_id },
                            ObjectLink { object_id },
                            LightLink::from_light(light_id, &light),
                            Spinner {
                                angle: 0.0,
                                rate: -40.0 / 180.0 * PI,
                            },
                            Pickup {
                                range: 5.0,
                                pickup_type: PickupType::Ammo(4),
                            },
                        ))
                        .id(),
                );
                objects.push(object_id);
                lights.push(light_id);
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
                    tangible: false,
                    entity: None,
                });
                let light = Light {
                    position: entity.position + Vec3::Y * 0.6,
                    callback_id: 0,
                    color: Vec3::new(0.0, 0.8, 0.476),
                    radius: 2.0,
                    strength: 1.0,
                    visible: true,
                };
                let light_id = phys_world.add_light(light.clone());
                phys_world.objects[object_id].entity = Some(
                    commands
                        .spawn((
                            Spatial::new_from_transform(room_id, transform, scale),
                            RoomTrack { room_id },
                            ObjectLink { object_id },
                            LightLink::from_light(light_id, &light),
                            Spinner {
                                angle: 0.0,
                                rate: -50.0 / 180.0 * PI,
                            },
                            Pickup {
                                range: 5.0,
                                pickup_type: PickupType::Ammo(1),
                            },
                        ))
                        .id(),
                );
                objects.push(object_id);
                lights.push(light_id);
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
                tangible: true,
                entity: None,
            });
            phys_world.objects[object_id].entity = Some(
                commands
                    .spawn((
                        Spatial::new_from_transform(room_id, transform, scale),
                        RoomTrack { room_id },
                        ObjectLink { object_id },
                        Spinner {
                            angle: 0.0,
                            rate: 20.0 / 180.0 * PI,
                        },
                        Sylva {
                            dropoff_range: 20.0,
                            needed: 7,
                            spawn_range: 12.0..25.0,
                            spawn_type: "tree".to_owned(),
                            spawn_count: 20,
                            spawn_offset: Vec3::NEG_Y * 4.0,
                            dropoff_cooldown: 0.0,
                            dropoff_rate: 1.0,
                            done: false,
                        },
                    ))
                    .id(),
            );
            objects.push(object_id);
        },
    ));
    spawn_logic.entry("tree".to_owned()).insert_entry(Box::new(
        |objects, _lights, phys_world, entity, room_id, rng, models, commands| {
            let scale = Vec3::splat(0.0);
            let transform = Transform {
                position: entity.position,
                rotation: Quat::IDENTITY,
            };
            let object_id = phys_world.add_object(Object {
                transform: transform.clone(),
                scale,
                model: models["tree"].clone(),
                materials: vec![
                    Material::Color(Vec3::ONE, "objColor".to_string()),
                    Material::Color(Vec3::ZERO, "emitColor".to_string()),
                    //Material::Texture(&texture3, "albedoTexture".to_string()),
                ],
                callback_id: 0,
                visibile: true,
                tangible: false,
                entity: None,
            });
            phys_world.objects[object_id].entity = Some(
                commands
                    .spawn((
                        Spatial::new_from_transform(room_id, transform, scale),
                        RoomTrack { room_id },
                        ObjectLink { object_id },
                        Grow {
                            scale: rng.random_range(1.5..3.1),
                            delay: rng.random_range(0.5..3.0),
                            duration: rng.random_range(4.0..15.0),
                            progress: 0.0,
                        },
                    ))
                    .id(),
            );
            objects.push(object_id);
        },
    ));

    spawn_logic
}
