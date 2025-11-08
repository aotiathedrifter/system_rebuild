use std::collections::HashMap;

use yaml_rust::Yaml;

use crate::{
    formation::Model,
    snow::{ShaderProgram, Texture, TextureType},
};

pub struct AssetLoader {
    texture_path: String,
    model_path: String,
    audio_path: String,
    shader_path: String,
    // TODO: Add tracking of loaded assets?
}

impl AssetLoader {
    pub fn new(path_config: &Yaml) -> Result<Self, String> {
        let root_path = match path_config["asset_root"].as_str() {
            Some(root_path) => root_path.to_owned(),
            None => {
                return Err(String::from(
                    "Config error: 'paths.asset_root' was not a string",
                ));
            }
        };
        let texture_path = match path_config["textures"].as_str() {
            Some(texture_path) => root_path.clone() + "/" + texture_path,
            None => {
                return Err(String::from(
                    "Config error: 'paths.textures' was not a string",
                ));
            }
        };
        let model_path = match path_config["models"].as_str() {
            Some(model_path) => root_path.clone() + "/" + model_path,
            None => {
                return Err(String::from(
                    "Config error: 'paths.models' was not a string",
                ));
            }
        };
        let audio_path = match path_config["audio"].as_str() {
            Some(audio_path) => root_path.clone() + "/" + audio_path,
            None => {
                return Err(String::from("Config error: 'paths.audio' was not a string"));
            }
        };
        let shader_path = match path_config["shaders"].as_str() {
            Some(shader_path) => root_path.clone() + "/" + shader_path,
            None => {
                return Err(String::from(
                    "Config error: 'paths.shaders' was not a string",
                ));
            }
        };
        Ok(Self {
            texture_path,
            model_path,
            audio_path,
            shader_path,
        })
    }

    pub fn load_textures(
        &mut self,
        textures: &Yaml,
        max_anisotropy: f32,
    ) -> Result<HashMap<String, Texture>, String> {
        let mut result = HashMap::new();
        let textures = match textures.as_hash() {
            Some(textures) => textures,
            None => return Err(String::from("Texture config not correctly formatted")),
        };
        for (texture_name, texture_path) in textures.iter() {
            let texture_name = match texture_name.as_str() {
                Some(texture_name) => texture_name,
                None => return Err(String::from("Texture name wasn't a string")),
            };
            let texture_path = match texture_path.as_str() {
                Some(texture_path) => texture_path,
                None => return Err(format!("Texture path wasn't a string for {}", texture_name)),
            };
            let texture_path = self.texture_path.clone() + "/" + texture_path;
            // TODO: Support configuring anisotropy, repeat mode, filtering, etc
            let texture = match Texture::load_from_image(
                &texture_path,
                max_anisotropy,
                TextureType::Color,
                crate::snow::TextureFilter::Nearest,
            ) {
                Ok(texture) => texture,
                Err(e) => {
                    return Err(format!(
                        "Couldn't load texture {} at {}: {}",
                        texture_name, texture_path, e
                    ));
                }
            };
            result.entry(texture_name.to_owned()).or_insert(texture);
        }
        Ok(result)
    }

    pub fn load_models(&mut self, models: &Yaml) -> Result<HashMap<String, Model>, String> {
        let mut result = HashMap::new();
        let models = match models.as_hash() {
            Some(models) => models,
            None => return Err(String::from("Model config not correctly formatted")),
        };
        for (model_name, model_path) in models.iter() {
            let model_name = match model_name.as_str() {
                Some(model_name) => model_name,
                None => return Err(String::from("Model name wasn't a string")),
            };
            let model_path = match model_path.as_str() {
                Some(model_path) => model_path,
                None => return Err(format!("Model path wasn't a string for {}", model_name)),
            };
            let model_path = self.model_path.clone() + "/" + model_path;
            let model = match Model::load_model(&model_path, true) {
                Ok(model) => model,
                Err(e) => {
                    return Err(format!(
                        "Could not load model {} at {}: {}",
                        model_name, model_path, e
                    ));
                }
            };
            result.entry(model_name.to_owned()).or_insert(model);
        }
        Ok(result)
    }

    pub fn load_shaders(
        &mut self,
        shaders: &Yaml,
    ) -> Result<HashMap<String, ShaderProgram>, String> {
        let mut result = HashMap::new();
        let shaders = match shaders.as_hash() {
            Some(shaders) => shaders,
            None => return Err(String::from("Shader map not correctly formatted")),
        };
        for (shader_name, shader_paths) in shaders.iter() {
            let shader_name = match shader_name.as_str() {
                Some(shader_name) => shader_name,
                None => return Err(String::from("Shader name wasn't a string")),
            };
            if !shader_paths.is_array() {
                return Err(format!(
                    "Shader paths not correctly formatted for shader: {}",
                    shader_name
                ));
            }
            let shader_paths = shader_paths.as_vec().unwrap();
            if shader_paths.len() != 2 {
                return Err(format!(
                    "Shaders currently only support vertex and fragment shader pairs: {}",
                    shader_name
                ));
            }
            let vertex_path = match shader_paths[0].as_str() {
                Some(vertex_path) => vertex_path,
                None => {
                    return Err(format!(
                        "Vertex shader path not correcly formatted for shader: {}",
                        shader_name
                    ));
                }
            };
            let fragment_path = match shader_paths[1].as_str() {
                Some(fragment_path) => fragment_path,
                None => {
                    return Err(format!(
                        "Fragment shader path not correcly formatted for shader: {}",
                        shader_name
                    ));
                }
            };

            let program = match ShaderProgram::new_vert_frag_from_files(
                (self.shader_path.clone() + "/" + vertex_path).as_str(),
                (self.shader_path.clone() + "/" + fragment_path).as_str(),
            ) {
                Ok(program) => program,
                Err(e) => return Err(format!("Could not create shader '{}': {}", shader_name, e)),
            };
            result.entry(shader_name.to_owned()).or_insert(program);
        }
        Ok(result)
    }
}
