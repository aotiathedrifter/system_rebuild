use std::{collections::HashMap, fs};

use glam::{Quat, Vec3};
use yaml_rust::{Yaml, YamlLoader};

use crate::formation::Model;

#[derive(Clone)]
pub enum EntityProp {
    Scalar(f32),
    Range((f32, f32)),
    Vector(Vec3),
    String(String),
}

pub struct EntityPrefab {
    pub name: String,
    pub entity_type: String,
    pub position: Vec3,
    pub properties: HashMap<String, EntityProp>,
}

pub struct AttachmentPrefab {
    pub position: Vec3,
    pub rotation: Quat,
}

pub struct RoomPrefab<'a> {
    pub model: &'a Model,
    pub entities: Vec<EntityPrefab>,
    pub attachments: Vec<AttachmentPrefab>,
}

fn parse_single_position(entry: &Yaml) -> Result<Vec3, String> {
    if !entry.as_vec().is_some_and(|vec| vec.len() == 3) {
        return Err(String::from("Position is not correctly formatted"));
    }
    let entry = entry.as_vec().unwrap();

    Ok(Vec3::new(
        match entry[0].as_f64() {
            Some(x) => x as f32,
            None => return Err(String::from("Position x is not correctly formatted")),
        },
        match entry[1].as_f64() {
            Some(y) => y as f32,
            None => return Err(String::from("Position y is not correctly formatted")),
        },
        match entry[2].as_f64() {
            Some(z) => z as f32,
            None => return Err(String::from("Position z is not correctly formatted")),
        },
    ))
}

fn parse_positions(entry: &Yaml) -> Result<Vec<Vec3>, String> {
    let mut result = Vec::new();
    let first_pass = match entry.as_vec() {
        Some(vector) => vector,
        None => return Err(String::from("Position is not correctly formatted")),
    };

    if first_pass.is_empty() {
        return Err(String::from("Position is not correctly formatted"));
    }

    if first_pass[0].is_array() {
        // List of positions
        for (i, position) in first_pass.iter().enumerate() {
            match parse_single_position(position) {
                Ok(position) => result.push(position),
                Err(e) => return Err(format!("Failed to parse position at index {}: {}", i, e)),
            }
        }
    } else {
        // Single position
        match parse_single_position(entry) {
            Ok(position) => result.push(position),
            Err(e) => return Err(format!("Failed to parse position: {}", e)),
        }
    }

    Ok(result)
}

fn get_effective_props(
    entry: &Yaml,
    shared_defs: &Yaml,
) -> Result<HashMap<String, EntityProp>, String> {
    let mut map = match entry["extends"].as_str() {
        Some(next_def) => {
            let definition = &shared_defs[next_def];
            if definition.is_null() {
                return Err(format!("No shared def for {}", next_def));
            }
            match get_effective_props(definition, shared_defs) {
                Ok(map) => map,
                Err(e) => return Err(format!("Could not inherit from {}: {}", next_def, e)),
            }
        }
        None => HashMap::new(),
    };

    let props = match entry.as_hash() {
        Some(props) => props,
        None => return Err(String::from("Attachments not correctly formatted")),
    };

    for (prop_name, prop) in props.iter() {
        let name = match prop_name.as_str() {
            Some(name) => name.to_owned(),
            None => return Err(String::from("Prop name not correctly formatted")),
        };
        if ["position", "extends"].contains(&name.as_str()) {
            continue;
        }

        if let Some(vec) = prop.as_vec() {
            if vec.len() == 2 {
                let val_a = match vec[0].as_f64() {
                    Some(val) => val as f32,
                    None => return Err(format!("Bad first value for range {}", name)),
                };
                let val_b = match vec[1].as_f64() {
                    Some(val) => val as f32,
                    None => return Err(format!("Bad second value for range {}", name)),
                };
                map.entry(name)
                    .insert_entry(EntityProp::Range((val_a.min(val_b), val_a.max(val_b))));
            } else if vec.len() == 3 {
                let vector = match parse_single_position(entry) {
                    Ok(vector) => vector,
                    Err(e) => return Err(format!("Couldn't parse vector {}: {}", name, e)),
                };
                map.entry(name).insert_entry(EntityProp::Vector(vector));
            } else {
                return Err(format!("Wrong number of elements for {}", name));
            }
        } else if let Some(scalar) = prop.as_f64() {
            map.entry(name)
                .insert_entry(EntityProp::Scalar(scalar as f32));
        } else if let Some(string) = prop.as_str() {
            map.entry(name)
                .insert_entry(EntityProp::String(string.to_owned()));
        }
    }

    Ok(map)
}

impl<'a> RoomPrefab<'a> {
    pub fn from_file(path: &str, models: &'a HashMap<String, Model>) -> Result<Self, String> {
        let config_content = match fs::read_to_string(path) {
            Ok(config_content) => config_content,
            Err(e) => return Err(format!("Could not open file at {}: {}", path, e)),
        };
        let room_config = YamlLoader::load_from_str(config_content.as_str());
        let room_config = match &room_config {
            Ok(room_config) => &room_config[0],
            Err(e) => return Err(format!("Could not parse room config at {}: {}", path, e)),
        };

        // Load layout configuration
        let model = match room_config["model"].as_str() {
            Some(model_name) => model_name,
            None => {
                return Err(format!(
                    "Room config at {} is missing a `model` property",
                    path
                ));
            }
        };

        let model = match models.get(model) {
            Some(model) => model,
            None => {
                return Err(format!(
                    "The model '{}' is not loaded when attempting to create room from {}",
                    model, path
                ));
            }
        };

        // Load attachments
        let mut attachments = Vec::new();

        let attachment_config = match room_config["attachments"].as_hash() {
            Some(attachment_config) => attachment_config,
            None => return Err(String::from("Attachments not correctly formatted")),
        };

        for (attachment_name, attachment) in attachment_config.iter() {
            let name = match attachment_name.as_str() {
                Some(name) => name,
                None => return Err(String::from("Attachment name not correctly formatted")),
            };

            let position = match parse_positions(&attachment["position"]) {
                Ok(positions) => positions,
                Err(e) => {
                    return Err(format!(
                        "Couldn't parse position for attachment {}: {}",
                        name, e
                    ));
                }
            };
            if position.len() != 1 {
                return Err(format!(
                    "Coulsn't parse position for attachment {}: attachments don't support position lists",
                    name
                ));
            }

            // TODO: Support arbitrary rotations
            let rotation = match attachment["rotation"].as_f64() {
                Some(rotation) => rotation as f32,
                None => return Err(format!("Could not parse rotation for attachment {}", name)),
            };

            attachments.push(AttachmentPrefab {
                position: position[0],
                rotation: Quat::from_rotation_y(rotation),
            });
        }

        // Load entities
        let mut entities = Vec::new();

        let entity_defs = room_config["entities"].as_vec();
        if let Some(entity_defs) = entity_defs {
            for entity in entity_defs {
                let properties = match get_effective_props(entity, &room_config["shared"]) {
                    Ok(props) => props,
                    Err(e) => return Err(format!("Could not parse props: {}", e)),
                };

                let entity_type = match properties.get("type") {
                    Some(entity_type) => match entity_type {
                        EntityProp::String(entity_type) => entity_type,
                        _ => return Err(String::from("Entity type is not a string")),
                    },
                    None => return Err(String::from("Entity is missing a type")),
                };

                // TODO: make name unique
                let name = match properties.get("name") {
                    Some(name) => match name {
                        EntityProp::String(name) => name.to_owned(),
                        _ => {
                            return Err(format!(
                                "Entity name is not a string for type {}",
                                entity_type
                            ));
                        }
                    },
                    None => entity_type.clone(),
                };

                let positions = match parse_positions(&entity["position"]) {
                    Ok(positions) => positions,
                    Err(e) => return Err(format!("Could not parse positions for {}: {}", name, e)),
                };

                for position in positions {
                    entities.push(EntityPrefab {
                        name: name.clone(),
                        entity_type: entity_type.clone(),
                        position,
                        properties: properties.clone(),
                    });
                }
            }
        } else if !room_config["entities"].is_null() {
            return Err(String::from("Entities not correctly formatted"));
        }

        Ok(Self {
            model,
            entities,
            attachments,
        })
    }
}
