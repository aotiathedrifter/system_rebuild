use glam::Vec3;
use gltf::json::extensions::mesh;
use ogl33::{GL_LINES, GL_TRIANGLES, GL_UNSIGNED_INT, GLenum, glDrawElements};

use crate::{crystal::AABB, snow};

pub type Vertex = [f32; 11];
pub type TriIndexes = [u32; 3];
pub type LineIndexes = [u32; 2];
pub type Triangle = [Vec3; 3];

const CUBE_VERTICES: [Vertex; 24] = [
    [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
    [-1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, -1.0, 1.0, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [1.0, -1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
    //
    [1.0, 1.0, -1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
    [1.0, -1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, -1.0, -1.0, 0.0, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0],
    //
    [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
    [1.0, -1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
    [1.0, -1.0, -1.0, 0.5, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
    [1.0, 1.0, -1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0],
    //
    [-1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
    [-1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, -1.0, -1.0, 0.5, 0.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, -1.0, 1.0, 1.0, 1.0, 0.5, 0.0, 1.0, 0.0, 0.0, 0.0],
    //
    [1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
    [1.0, 1.0, -1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, 1.0, -1.0, 1.0, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, 1.0, 1.0, 0.5, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0],
    //
    [1.0, -1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
    [-1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, -1.0, -1.0, 0.5, 1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
    [1.0, -1.0, -1.0, 1.0, 0.5, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0],
];

const CUBE_INDICES: [TriIndexes; 12] = [
    [0, 1, 3],
    [1, 2, 3],
    [4, 5, 7],
    [5, 6, 7],
    [8, 9, 11],
    [9, 10, 11],
    [12, 13, 15],
    [13, 14, 15],
    [16, 17, 19],
    [17, 18, 19],
    [20, 21, 23],
    [21, 22, 23],
];

const PLANE_VERTICES: [Vertex; 4] = [
    [1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
    [1.0, 0.0, -1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, 0.0, -1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0],
];

const PLANE_INDICES: [TriIndexes; 2] = [[0, 1, 3], [1, 2, 3]];

const PORTAL_SECONDARY_OFFSET: f32 = -0.1;

const PORTAL_VERTICES: [Vertex; 8] = [
    [1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
    [1.0, 0.0, -1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, 0.0, -1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [-1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0],
    [
        1.0,
        PORTAL_SECONDARY_OFFSET,
        1.0,
        1.0,
        1.0,
        1.0,
        1.0,
        1.0,
        0.0,
        0.0,
        0.0,
    ],
    [
        1.0,
        PORTAL_SECONDARY_OFFSET,
        -1.0,
        1.0,
        1.0,
        1.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
    ],
    [
        -1.0,
        PORTAL_SECONDARY_OFFSET,
        -1.0,
        1.0,
        1.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
    ],
    [
        -1.0,
        PORTAL_SECONDARY_OFFSET,
        1.0,
        1.0,
        1.0,
        1.0,
        0.0,
        1.0,
        0.0,
        0.0,
        0.0,
    ],
];

const PORTAL_INDICES: [TriIndexes; 4] = [[0, 1, 3], [1, 2, 3], [4, 5, 7], [5, 6, 7]];

const LINE_VERTICES: [Vertex; 2] = [
    [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
    [1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0],
];

const LINE_INDICES: [LineIndexes; 1] = [[0, 1]];

fn calculate_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let side_a = (a - b).try_normalize();
    let side_b = (c - b).try_normalize();
    if side_a.is_some() && side_b.is_some() {
        side_b.unwrap().cross(side_a.unwrap())
    } else {
        Vec3::Y
    }
}

fn calculate_normals(verticies: &mut [Vertex], indicies: &[TriIndexes]) {
    for triangle_idx in indicies {
        let vert_a = &verticies[triangle_idx[0] as usize];
        let vert_b = &verticies[triangle_idx[1] as usize];
        let vert_c = &verticies[triangle_idx[2] as usize];
        let normal = calculate_normal(
            Vec3::new(vert_a[0], vert_a[1], vert_a[2]),
            Vec3::new(vert_b[0], vert_b[1], vert_b[2]),
            Vec3::new(vert_c[0], vert_c[1], vert_c[2]),
        );
        const NORMAL_START: usize = 8;
        verticies[triangle_idx[0] as usize][NORMAL_START + 0] = normal.x;
        verticies[triangle_idx[1] as usize][NORMAL_START + 0] = normal.x;
        verticies[triangle_idx[2] as usize][NORMAL_START + 0] = normal.x;
        verticies[triangle_idx[0] as usize][NORMAL_START + 1] = normal.y;
        verticies[triangle_idx[1] as usize][NORMAL_START + 1] = normal.y;
        verticies[triangle_idx[2] as usize][NORMAL_START + 1] = normal.y;
        verticies[triangle_idx[0] as usize][NORMAL_START + 2] = normal.z;
        verticies[triangle_idx[1] as usize][NORMAL_START + 2] = normal.z;
        verticies[triangle_idx[2] as usize][NORMAL_START + 2] = normal.z;
    }
}

#[derive(Clone)]
pub struct Model {
    vao: snow::VAO,
    elements: usize,
    primitive_type: GLenum,
    pub mesh: Option<Vec<Triangle>>,
}

// TODO: Support generating meshes for built-in models
impl Model {
    fn gen_mesh(verts: &[Vertex], tri_indicies: &[TriIndexes]) -> Vec<[Vec3; 3]> {
        let mut triangles = Vec::new();
        let vert_to_pos = |vert: &Vertex| Vec3::new(vert[0], vert[1], vert[2]);
        for indicies in tri_indicies {
            triangles.push([
                vert_to_pos(&verts[indicies[0] as usize]),
                vert_to_pos(&verts[indicies[1] as usize]),
                vert_to_pos(&verts[indicies[2] as usize]),
            ]);
        }
        triangles
    }

    pub fn gen_cube(save_mesh: bool) -> Result<Self, String> {
        let mut cube_verts = CUBE_VERTICES.clone();
        calculate_normals(&mut cube_verts, &CUBE_INDICES);
        let vao = snow::VAO::new_from_data(
            bytemuck::cast_slice(&cube_verts),
            bytemuck::cast_slice(&CUBE_INDICES),
            size_of::<Vertex>(),
        );
        if let Ok(vao) = vao {
            let mesh = match save_mesh {
                true => Some(Self::gen_mesh(&cube_verts, &CUBE_INDICES)),
                false => None,
            };
            Ok(Self {
                vao,
                elements: CUBE_INDICES.len() * 3,
                primitive_type: GL_TRIANGLES,
                mesh,
            })
        } else {
            Err(vao.err().unwrap())
        }
    }

    pub fn gen_plane(save_mesh: bool) -> Result<Self, String> {
        let mut plane_verts = PLANE_VERTICES.clone();
        calculate_normals(&mut plane_verts, &PLANE_INDICES);
        let vao = snow::VAO::new_from_data(
            bytemuck::cast_slice(&plane_verts),
            bytemuck::cast_slice(&PLANE_INDICES),
            size_of::<Vertex>(),
        );
        if let Ok(vao) = vao {
            let mesh = match save_mesh {
                true => Some(Self::gen_mesh(&plane_verts, &PLANE_INDICES)),
                false => None,
            };
            Ok(Self {
                vao,
                elements: PLANE_INDICES.len() * 3,
                primitive_type: GL_TRIANGLES,
                mesh,
            })
        } else {
            Err(vao.err().unwrap())
        }
    }

    pub fn gen_portal_surface(save_mesh: bool) -> Result<Self, String> {
        let mut plane_verts = PORTAL_VERTICES.clone();
        calculate_normals(&mut plane_verts, &PORTAL_INDICES);
        let vao = snow::VAO::new_from_data(
            bytemuck::cast_slice(&plane_verts),
            bytemuck::cast_slice(&PORTAL_INDICES),
            size_of::<Vertex>(),
        );
        if let Ok(vao) = vao {
            let mesh = match save_mesh {
                true => Some(Self::gen_mesh(&plane_verts, &PORTAL_INDICES)),
                false => None,
            };
            Ok(Self {
                vao,
                elements: PORTAL_INDICES.len() * 3,
                primitive_type: GL_TRIANGLES,
                mesh,
            })
        } else {
            Err(vao.err().unwrap())
        }
    }

    pub fn gen_line() -> Result<Self, String> {
        let vao = snow::VAO::new_from_data(
            bytemuck::cast_slice(&LINE_VERTICES),
            bytemuck::cast_slice(&LINE_INDICES),
            size_of::<Vertex>(),
        );
        if let Ok(vao) = vao {
            Ok(Self {
                vao,
                elements: LINE_INDICES.len() * 2,
                primitive_type: GL_LINES,
                mesh: None,
            })
        } else {
            Err(vao.err().unwrap())
        }
    }

    pub fn load_model(path: &str, save_mesh: bool) -> Result<Self, String> {
        let model = gltf::import(path);
        if !model.is_ok() {
            // TODO: Better error handling
            return Err(String::from("Could not load model file"));
        }
        let (doc, buffers, _) = model.unwrap();

        let mut model_verts: Vec<Vertex> = Vec::new();
        let mut model_indicies: Vec<TriIndexes> = Vec::new();

        let mut base_idx = 0;
        for mesh in doc.meshes() {
            for primitive in mesh.primitives() {
                let color = primitive
                    .material()
                    .pbr_metallic_roughness()
                    .base_color_factor();
                let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()].0));
                let indicies = reader.read_indices().unwrap().into_u32();
                let mut positions = reader.read_positions().unwrap();
                let mut normals = reader.read_normals().unwrap();
                let mut uvs = match reader.read_tex_coords(0) {
                    Some(uvs) => Some(uvs.into_f32()),
                    None => None,
                };

                let min_len = positions.len().min(normals.len()).min(if uvs.is_some() {
                    uvs.as_ref().unwrap().len()
                } else {
                    positions.len()
                });
                for _i in 0..min_len {
                    let pos = positions.next().unwrap_or([0.0, 0.0, 0.0]);
                    let norm = normals.next().unwrap_or([0.0, 0.0, 0.0]);
                    let uvs = match &mut uvs {
                        Some(uvs) => uvs.next().unwrap_or([0.0, 0.0]),
                        None => [0.0, 0.0],
                    };
                    model_verts.push([
                        pos[0], pos[1], pos[2], color[0], color[1], color[2], uvs[0], uvs[1],
                        norm[0], norm[1], norm[2],
                    ])
                }

                let mut temp_tri = [0; 3];
                for (i, idx) in indicies.into_iter().enumerate() {
                    temp_tri[i % 3] = base_idx + idx;
                    if i % 3 == 2 {
                        model_indicies.push(temp_tri.clone());
                    }
                }
                base_idx = model_verts.len() as u32;
            }
        }
        let vao = snow::VAO::new_from_data(
            bytemuck::cast_slice(&model_verts),
            bytemuck::cast_slice(&model_indicies),
            size_of::<Vertex>(),
        );
        let mesh = match save_mesh {
            true => Some(Self::gen_mesh(&model_verts, &model_indicies)),
            false => None,
        };
        if let Ok(vao) = vao {
            Ok(Self {
                vao,
                elements: model_indicies.len() * 3,
                primitive_type: GL_TRIANGLES,
                mesh,
            })
        } else {
            Err(vao.err().unwrap())
        }
    }

    pub fn bind(&self) {
        self.vao.bind();
    }

    pub fn draw(&self) {
        unsafe {
            glDrawElements(
                self.primitive_type,
                self.elements as i32,
                GL_UNSIGNED_INT,
                0 as *const _,
            );
        }
    }

    pub fn bind_and_draw(&self) {
        self.bind();
        self.draw();
    }

    pub fn get_aabb(&self) -> Result<AABB, String> {
        match &self.mesh {
            Some(mesh) => {
                if mesh.len() == 0 {
                    return Err(String::from("Mesh has no verticies. Cannot generate AABB."));
                }
                let mut min = mesh[0][0];
                let mut max = min;
                for tri in mesh {
                    for vert in tri {
                        min = min.min(*vert);
                        max = max.max(*vert);
                    }
                }
                Ok(AABB::new(min, max))
            }
            None => {
                return Err(String::from(
                    "Model was not loaded with its mesh. Cannot generate AABB.",
                ));
            }
        }
    }
}
