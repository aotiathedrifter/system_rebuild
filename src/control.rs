use std::collections::HashMap;

use glam::Vec3;
use glfw::{Action, Key, PWindow};
use serde::Deserialize;
use yaml_rust::Yaml;

// TODO: Figure out how to move this out (setting up a generic constrained by Deserialize requires a lifetime, a topic I don't completely understand right now)
#[derive(Hash, PartialEq, Eq, Deserialize, Debug, Clone, Copy)]
pub enum InputAction {
    Quit,
    Debug,
    CubeMod,
    CubeRot,
    Forward,
    Backward,
    Left,
    Right,
    Up,
    Down,
    Sprint,
    Unfocus,
    Restart,
    MidgameReset,
}

pub struct ActionMap(HashMap<InputAction, Vec<Key>>);
impl ActionMap {
    pub fn new(keyconfig: &Yaml) -> Result<Self, String> {
        let mut action_map = HashMap::new();
        println!("Keyconfig {:?}", keyconfig);

        let keyconfig = match keyconfig.as_hash() {
            Some(keyconfig) => keyconfig,
            None => return Err(String::from("Keyconfig not correctly formatted")),
        };

        for (input_action, keys_names) in keyconfig.iter() {
            let input_action = match input_action.as_str() {
                Some(input_action) => input_action,
                None => return Err(String::from("Action in keyconfig not correctly formatted")),
            };

            if !keys_names.is_array() {
                return Err(format!(
                    "Keys not correctly formatted for action: {}",
                    input_action
                ));
            }
            let key_names = keys_names.as_vec().unwrap();

            let mut keys = Vec::new();

            for key_name in key_names.iter() {
                let key_name = match key_name.as_str() {
                    Some(key_name) => key_name,
                    None => {
                        return Err(format!(
                            "Key entry not correctly formatted for action: {}",
                            input_action
                        ));
                    }
                };

                let key = match serde_json::from_str::<Key>(format!("\"{}\"", key_name).as_str()) {
                    Ok(key) => key,
                    Err(_) => {
                        return Err(format!(
                            "Invalid key name for action: {}, {}",
                            input_action, key_name
                        ));
                    }
                };

                keys.push(key);
            }

            let input_action =
                match serde_json::from_str::<InputAction>(format!("\"{}\"", input_action).as_str())
                {
                    Ok(input_action) => input_action,
                    Err(_) => return Err(format!("Unknown action in keyconfig: {}", input_action)),
                };

            action_map.entry(input_action).insert_entry(keys);
        }

        Ok(Self(action_map))
    }

    pub fn check_action(&self, action: InputAction, window: &PWindow) -> bool {
        match self.0.get(&action) {
            Some(keys) => {
                for key in keys {
                    if window.get_key(*key) == Action::Press {
                        return true;
                    }
                }
                false
            }
            None => false,
        }
    }

    pub fn get_vec3(&self, actions: &[InputAction; 6], window: &PWindow) -> Vec3 {
        let axes = [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ];
        let mut result = Vec3::ZERO;
        for (i, action) in actions.iter().enumerate() {
            if self.check_action(*action, window) {
                result += axes[i];
            }
        }
        result
    }
}
