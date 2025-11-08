use core::f32;
use std::{
    ffi::{CStr, CString},
    fs,
};

use glam::{Mat4, Vec2, Vec3, Vec4};
use glfw::PWindow;
use image::ImageReader;
use ogl33::{
    GL_ARRAY_BUFFER, GL_CLAMP_TO_EDGE, GL_COLOR_ATTACHMENT0, GL_COLOR_BUFFER_BIT,
    GL_COMPILE_STATUS, GL_DEPTH_ATTACHMENT, GL_DEPTH_BUFFER_BIT, GL_DEPTH_COMPONENT,
    GL_DEPTH_STENCIL, GL_DEPTH_STENCIL_ATTACHMENT, GL_DEPTH24_STENCIL8, GL_DRAW_FRAMEBUFFER,
    GL_ELEMENT_ARRAY_BUFFER, GL_FALSE, GL_FLOAT, GL_FRAGMENT_SHADER, GL_FRAMEBUFFER,
    GL_FRAMEBUFFER_COMPLETE, GL_LINEAR, GL_LINEAR_MIPMAP_LINEAR, GL_LINK_STATUS, GL_NEAREST,
    GL_READ_FRAMEBUFFER, GL_REPEAT, GL_RGBA, GL_RGBA32F, GL_STATIC_DRAW, GL_STENCIL_BUFFER_BIT,
    GL_TEXTURE_2D, GL_TEXTURE_2D_MULTISAMPLE, GL_TEXTURE_MAG_FILTER, GL_TEXTURE_MIN_FILTER,
    GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T, GL_TEXTURE0, GL_TRUE, GL_UNSIGNED_BYTE,
    GL_UNSIGNED_INT_24_8, GL_VERTEX_SHADER, GLenum, GLuint, glActiveTexture, glAttachShader,
    glBindBuffer, glBindFramebuffer, glBindTexture, glBindVertexArray, glBlitFramebuffer,
    glBufferData, glCheckFramebufferStatus, glClear, glClearColor, glCompileShader,
    glCreateProgram, glCreateShader, glDeleteFramebuffers, glDeleteShader, glDeleteTextures,
    glDrawBuffer, glDrawBuffers, glEnableVertexAttribArray, glFramebufferTexture2D, glGenBuffers,
    glGenFramebuffers, glGenTextures, glGenVertexArrays, glGenerateMipmap, glGetFloatv,
    glGetProgramInfoLog, glGetProgramiv, glGetShaderInfoLog, glGetShaderiv, glGetUniformLocation,
    glLinkProgram, glReadBuffer, glShaderSource, glTexImage2D, glTexImage2DMultisample,
    glTexParameterf, glTexParameteri, glUniform1f, glUniform1i, glUniform2f, glUniform2fv,
    glUniform3f, glUniform4f, glUniformMatrix4fv, glUseProgram, glVertexAttribPointer, glViewport,
    load_gl_with,
};

const GL_TEXTURE_MAX_ANISOTROPY_EXT: GLenum = 0x84FE;
const GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT: GLenum = 0x84FF;

pub fn load_opengl_functions(window: &mut PWindow) {
    unsafe {
        load_gl_with(|f_name| {
            std::mem::transmute(window.get_proc_address(CStr::from_ptr(f_name).to_str().unwrap()))
        });
    }
}

pub fn set_clear_color(color: Vec3) {
    unsafe {
        glClearColor(color.x, color.y, color.z, 1.0);
    }
}

pub fn set_viewport(x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        glViewport(x, y, w, h);
    }
}

pub fn clear(color: bool, depth: bool, stencil: bool) {
    let mut flags = 0;
    if color {
        flags |= GL_COLOR_BUFFER_BIT;
    }
    if depth {
        flags |= GL_DEPTH_BUFFER_BIT;
    }
    if stencil {
        flags |= GL_STENCIL_BUFFER_BIT;
    }
    unsafe {
        glClear(flags);
    }
}

// Example of getting info about uniforms
/*let mut param_out: GLint = 0;
let mut name: [u8; 100] = [0; 100];
let mut name_len: GLsizei = 0;
let mut u_size: GLint = 0;
let mut u_type: GLenum = 0;
glGetProgramiv(program.0, GL_ACTIVE_UNIFORMS, &mut param_out);
glGetActiveUniform(
    program.0,
    0,
    100,
    &mut name_len,
    &mut u_size,
    &mut u_type,
    name.as_mut_ptr().cast(),
);*/

// Example of drawing without indices
//glDrawArrays(GL_TRIANGLES, 0, 3);

// TODO: Make generic
fn set_pos_col_uv_attribs(vert_size: usize) {
    unsafe {
        // Enable vertex attribute (position)
        glVertexAttribPointer(
            0,
            3,
            GL_FLOAT,
            GL_FALSE,
            vert_size.try_into().unwrap(),
            0 as *const _,
        );
        glEnableVertexAttribArray(0);

        // Enable vertex attribute (color)
        glVertexAttribPointer(
            1,
            3,
            GL_FLOAT,
            GL_FALSE,
            vert_size.try_into().unwrap(),
            (size_of::<f32>() * 3) as *const _,
        );
        glEnableVertexAttribArray(1);

        // Enable vertex attribute (uv_coords)
        glVertexAttribPointer(
            2,
            2,
            GL_FLOAT,
            GL_FALSE,
            vert_size.try_into().unwrap(),
            (size_of::<f32>() * 6) as *const _,
        );
        glEnableVertexAttribArray(2);

        // Enable vertex attribute (normal)
        glVertexAttribPointer(
            3,
            3,
            GL_FLOAT,
            GL_FALSE,
            vert_size.try_into().unwrap(),
            (size_of::<f32>() * 8) as *const _,
        );
        glEnableVertexAttribArray(3);
    }
}

#[derive(Clone)]
pub struct VAO(pub GLuint);
impl VAO {
    pub fn new() -> Option<Self> {
        let mut vao = 0;
        unsafe {
            glGenVertexArrays(1, &mut vao);
        }
        if vao != 0 { Some(Self(vao)) } else { None }
    }

    pub fn new_from_data(verts: &[u8], indices: &[u8], vert_size: usize) -> Result<Self, String> {
        let vao = Self::new();
        if !vao.is_some() {
            return Err(String::from("Could not create VAO"));
        }
        let vao = vao.unwrap();
        vao.bind();

        // Set vertex data
        let vbo = Buffer::new(BufferType::Array);
        if !vbo.is_some() {
            return Err(String::from("Could not create VBO"));
        }
        let vbo = vbo.unwrap();
        vbo.bind();

        Buffer::send_data(BufferType::Array, verts, GL_STATIC_DRAW);

        // Set index data
        let ebo = Buffer::new(BufferType::ElementArray);
        if !ebo.is_some() {
            return Err(String::from("Could not create element buffer"));
        }
        let ebo = ebo.unwrap();
        ebo.bind();

        Buffer::send_data(BufferType::ElementArray, indices, GL_STATIC_DRAW);

        set_pos_col_uv_attribs(vert_size);
        VAO::unbind();
        Ok(vao)
    }

    pub fn bind(&self) {
        unsafe {
            glBindVertexArray(self.0);
        }
    }

    pub fn unbind() {
        unsafe {
            glBindVertexArray(0);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferType {
    Array = GL_ARRAY_BUFFER as isize,
    ElementArray = GL_ELEMENT_ARRAY_BUFFER as isize,
}

pub struct Buffer(pub GLuint, pub BufferType);
impl Buffer {
    pub fn new(buf_type: BufferType) -> Option<Self> {
        let mut buffer = 0;
        unsafe {
            glGenBuffers(1, &mut buffer);
        }
        if buffer != 0 {
            Some(Self(buffer, buf_type))
        } else {
            None
        }
    }

    pub fn bind(&self) {
        unsafe {
            glBindBuffer(self.1 as GLenum, self.0);
        }
    }

    pub fn unbind(buf_type: BufferType) {
        unsafe {
            glBindBuffer(buf_type as GLenum, 0);
        }
    }

    pub fn send_data(buf_type: BufferType, data: &[u8], usage: GLenum) {
        unsafe {
            glBufferData(
                buf_type as GLenum,
                data.len().try_into().unwrap(),
                data.as_ptr().cast(),
                usage,
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderType {
    Vertex = GL_VERTEX_SHADER as isize,
    Fragment = GL_FRAGMENT_SHADER as isize,
}

pub struct Shader(pub GLuint);
impl Shader {
    pub fn new(shader_type: ShaderType, source: &str) -> Result<Self, String> {
        unsafe {
            // Create shader
            let shader = glCreateShader(shader_type as GLenum);
            if shader == 0 {
                return Err(String::from("Could not create shader"));
            }

            // Upload shader source
            glShaderSource(
                shader,
                1,
                &(source.as_bytes().as_ptr().cast()),
                &(source.len().try_into().unwrap()),
            );
            glCompileShader(shader);

            // Check shader compile success
            let mut success = 0;
            glGetShaderiv(shader, GL_COMPILE_STATUS, &mut success);

            if success == 0 {
                let mut log_buf: Vec<u8> = Vec::with_capacity(1024);
                let mut log_len: i32 = 0;

                glGetShaderInfoLog(shader, 1024, &mut log_len, log_buf.as_mut_ptr().cast());
                log_buf.set_len(log_len.try_into().unwrap());

                let err = format!(
                    "Shader compile error: {}",
                    String::from_utf8_lossy(&log_buf)
                );
                Err(err)
            } else {
                Ok(Self(shader))
            }
        }
    }

    pub fn mark_for_delete(&self) {
        unsafe {
            glDeleteShader(self.0);
        }
    }
}

pub struct ShaderProgram(pub GLuint);
impl ShaderProgram {
    pub fn new() -> Option<Self> {
        unsafe {
            let shader_program = glCreateProgram();
            if shader_program != 0 {
                Some(Self(shader_program))
            } else {
                None
            }
        }
    }

    pub fn new_vert_frag(vert_src: &str, frag_src: &str) -> Result<Self, String> {
        let vertex_shader = match Shader::new(ShaderType::Vertex, vert_src) {
            Ok(shader) => shader,
            Err(reason) => return Err(format!("Could not create vertex shader: {}", reason)),
        };

        let fragment_shader = match Shader::new(ShaderType::Fragment, frag_src) {
            Ok(shader) => shader,
            Err(reason) => return Err(format!("Could not create fragment shader: {}", reason)),
        };

        let program = match ShaderProgram::new() {
            Some(program) => program,
            None => return Err(String::from("Could not create shader program")),
        };

        program.attach_shader(&vertex_shader);
        program.attach_shader(&fragment_shader);

        let link = program.link();

        vertex_shader.mark_for_delete();
        fragment_shader.mark_for_delete();

        match link {
            Ok(_) => Ok(program),
            Err(err) => Err(err),
        }
    }

    pub fn new_vert_frag_from_files(vert_path: &str, frag_path: &str) -> Result<Self, String> {
        let vert_src = match fs::read_to_string(vert_path) {
            Ok(src) => src,
            Err(reason) => {
                return Err(format!(
                    "Could not load vertex shader from '{}': {}",
                    vert_path, reason
                ));
            }
        };
        let frag_src = match fs::read_to_string(frag_path) {
            Ok(src) => src,
            Err(reason) => {
                return Err(format!(
                    "Could not load fragment shader from '{}': {}",
                    frag_path, reason
                ));
            }
        };
        Self::new_vert_frag(vert_src.as_str(), frag_src.as_str())
    }

    pub fn attach_shader(&self, shader: &Shader) {
        unsafe {
            glAttachShader(self.0, shader.0);
        }
    }

    pub fn link(&self) -> Result<(), String> {
        unsafe {
            glLinkProgram(self.0);

            // Check shader program link status
            let mut success = 0;
            glGetProgramiv(self.0, GL_LINK_STATUS, &mut success);

            if success == 0 {
                let mut log_buf: Vec<u8> = Vec::with_capacity(1024);
                let mut log_len: i32 = 0;

                glGetProgramInfoLog(self.0, 1024, &mut log_len, log_buf.as_mut_ptr().cast());
                log_buf.set_len(log_len.try_into().unwrap());
                Err(format!(
                    "Program link error: {}",
                    String::from_utf8_lossy(&log_buf)
                ))
            } else {
                Ok(())
            }
        }
    }

    pub fn use_program(&self) {
        unsafe {
            glUseProgram(self.0);
        }
    }

    fn get_uniform_loc(&self, name: &str) -> i32 {
        unsafe { glGetUniformLocation(self.0, CString::new(name).unwrap().as_c_str().as_ptr()) }
    }

    pub fn set_float(&self, name: &str, value: f32) {
        unsafe {
            glUniform1f(self.get_uniform_loc(name), value);
        }
    }

    pub fn set_int(&self, name: &str, value: i32) {
        unsafe {
            glUniform1i(self.get_uniform_loc(name), value);
        }
    }

    pub fn set_vec2(&self, name: &str, value: &Vec2) {
        unsafe {
            glUniform2f(self.get_uniform_loc(name), value.x, value.y);
        }
    }

    pub fn set_vec2v(&self, name: &str, value: &Vec<Vec2>) {
        unsafe {
            glUniform2fv(
                self.get_uniform_loc(name),
                value.len().try_into().unwrap(),
                bytemuck::cast_slice(
                    &value.iter().map(|el| [el.x, el.y]).collect() as &Vec<[f32; 2]>
                )
                .as_ptr(),
            );
        }
    }

    pub fn set_vec3(&self, name: &str, value: &Vec3) {
        unsafe {
            glUniform3f(self.get_uniform_loc(name), value.x, value.y, value.z);
        }
    }

    pub fn set_vec4(&self, name: &str, value: &Vec4) {
        unsafe {
            glUniform4f(
                self.get_uniform_loc(name),
                value.x,
                value.y,
                value.z,
                value.w,
            );
        }
    }

    pub fn set_mat4(&self, name: &str, value: &Mat4) {
        unsafe {
            glUniformMatrix4fv(
                self.get_uniform_loc(name),
                1,
                GL_FALSE,
                value.as_ref().as_ptr(),
            );
        }
    }
}

#[derive(PartialEq, Eq)]
pub enum TextureType {
    Color,
    HDR,
    Depth,
    DepthStencil,
}

pub struct Texture {
    pub tex: GLuint,
    is_multisample: bool,
    anisotropy: Option<f32>,
    tex_type: TextureType,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy)]
pub enum TextureFilter {
    Nearest,
    Linear,
}

impl Texture {
    fn get_texture_target(is_multisample: bool) -> GLuint {
        if is_multisample {
            GL_TEXTURE_2D_MULTISAMPLE
        } else {
            GL_TEXTURE_2D
        }
    }

    // TODO: Parameterize via a Sampler?
    pub fn new(
        w: i32,
        h: i32,
        multisample: bool,
        mipmaps: bool,
        max_anisotropy: f32,
        repeat: bool,
        tex_type: TextureType,
        data: Option<&[u8]>,
        filter: TextureFilter,
    ) -> Option<Self> {
        let mut texture = 0;
        let mut anisotropy = None;
        let target = Self::get_texture_target(multisample);

        let internal_format = match tex_type {
            TextureType::Color => GL_RGBA,
            TextureType::HDR => GL_RGBA32F,
            TextureType::Depth => GL_DEPTH_COMPONENT,
            TextureType::DepthStencil => GL_DEPTH24_STENCIL8,
        };

        let format = match tex_type {
            TextureType::Color => GL_RGBA,
            TextureType::HDR => GL_RGBA,
            TextureType::Depth => GL_DEPTH_COMPONENT,
            TextureType::DepthStencil => GL_DEPTH_STENCIL,
        };

        let buffer_type = match tex_type {
            TextureType::Color => GL_UNSIGNED_BYTE,
            TextureType::HDR => GL_FLOAT,
            TextureType::Depth => GL_UNSIGNED_BYTE,
            TextureType::DepthStencil => GL_UNSIGNED_INT_24_8,
        };

        unsafe {
            glGenTextures(1, &mut texture);
            glBindTexture(target, texture);

            if multisample {
                if data.is_some() {
                    return None; // TODO: Initializing multisample with data? Throw better error?
                }
                // TODO: Customize sample count? Max samples?
                glTexImage2DMultisample(target, 4, internal_format, w, h, GL_TRUE);
            } else {
                let mut far_filter_mode = match filter {
                    TextureFilter::Nearest => GL_NEAREST,
                    TextureFilter::Linear => GL_LINEAR,
                };
                if mipmaps {
                    far_filter_mode = GL_LINEAR_MIPMAP_LINEAR;
                    anisotropy = get_supported_anisotropy(max_anisotropy);
                    if let Some(aniso) = anisotropy {
                        glTexParameterf(target, GL_TEXTURE_MAX_ANISOTROPY_EXT, aniso);
                    }
                }

                let repeat_mode = if repeat { GL_REPEAT } else { GL_CLAMP_TO_EDGE };

                glTexParameteri(target, GL_TEXTURE_WRAP_S, repeat_mode as i32);
                glTexParameteri(target, GL_TEXTURE_WRAP_T, repeat_mode as i32);
                glTexParameteri(target, GL_TEXTURE_MIN_FILTER, far_filter_mode as i32);
                glTexParameteri(
                    target,
                    GL_TEXTURE_MAG_FILTER,
                    match filter {
                        TextureFilter::Nearest => GL_NEAREST,
                        TextureFilter::Linear => GL_LINEAR,
                    } as i32,
                );

                glTexImage2D(
                    target,
                    0,
                    internal_format as i32,
                    w,
                    h,
                    0,
                    format,
                    buffer_type,
                    if data.is_some() {
                        data.unwrap().as_ptr().cast()
                    } else {
                        0 as *const _
                    },
                );

                if mipmaps {
                    glGenerateMipmap(target);
                }
            }
        }

        Some(Self {
            tex: texture,
            is_multisample: multisample,
            anisotropy,
            tex_type,
            width: w,
            height: h,
        })
    }

    pub fn load_from_image(
        path: &str,
        max_anisotropy: f32,
        tex_type: TextureType,
        filter: TextureFilter,
    ) -> Result<Self, String> {
        let image = match ImageReader::open(path) {
            Ok(image) => image,
            Err(reason) => {
                return Err(format!("Could not load texture: {}", reason.to_string()));
            }
        };
        let mut image = match image.decode() {
            Ok(image) => image,
            Err(reason) => return Err(format!("Could not decode image: {}", reason.to_string())),
        };
        image.apply_orientation(image::metadata::Orientation::FlipVertical);

        if let Some(tex) = Self::new(
            image.width() as i32,
            image.height() as i32,
            false,
            true,
            max_anisotropy,
            false,
            tex_type,
            Some(image.into_rgba8().as_ref()),
            filter,
        ) {
            Ok(tex)
        } else {
            Err(String::from("Could not generate texture"))
        }
    }

    pub fn set_active_texture(slot: u8) -> Result<(), String> {
        // TODO: Check with driver for max
        if slot < 30 {
            unsafe { glActiveTexture(GL_TEXTURE0 + slot as GLenum) };
            Ok(())
        } else {
            Err(format!("Requested texture slot is too high: {}", slot))
        }
    }

    pub fn delete(&self) {
        unsafe {
            glDeleteTextures(1, &self.tex);
        }
    }

    pub fn bind(&self) {
        unsafe {
            glBindTexture(Self::get_texture_target(self.is_multisample), self.tex);
        }
    }

    pub fn bind_to_slot(&self, slot: u8) -> Result<(), String> {
        Self::set_active_texture(slot)?;
        self.bind();
        Ok(())
    }

    pub fn unbind(&self) {
        unsafe { glBindTexture(Self::get_texture_target(self.is_multisample), 0) };
    }
}

fn get_supported_anisotropy(max_anisotropy: f32) -> Option<f32> {
    let mut value = 0.0;
    unsafe { glGetFloatv(GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT, &mut value) };

    if value > 0.0 {
        Some(value.min(max_anisotropy))
    } else {
        None
    }
}

#[derive(PartialEq, Eq)]
pub enum FramebufferBind {
    Normal,
    Read,
    Write,
}

pub struct Framebuffer {
    pub fbo: GLuint,
    pub color: Vec<Texture>,
    depth: Option<Texture>,
    has_stencil: bool,
    filter: TextureFilter,
}

impl Framebuffer {
    pub fn new(
        w: i32,
        h: i32,
        color_attachments: u8,
        multisample: bool,
        hdr: bool,
        depth: bool,
        stencil: bool,
        filter: TextureFilter,
    ) -> Result<Self, String> {
        // TODO: Validate color attachments isn't out of range
        let mut fbo = 0;
        let target = if multisample {
            GL_TEXTURE_2D_MULTISAMPLE
        } else {
            GL_TEXTURE_2D
        };
        unsafe {
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);

            let mut color = Vec::new();

            for i in 0..color_attachments {
                let color_tex = match Texture::new(
                    w,
                    h,
                    multisample,
                    false,
                    0.0,
                    false,
                    if hdr {
                        TextureType::HDR
                    } else {
                        TextureType::Color
                    },
                    None,
                    filter,
                ) {
                    Some(texture) => texture,
                    None => {
                        return Err(String::from("Could not generate framebuffer color texture"));
                    }
                };

                glFramebufferTexture2D(
                    GL_FRAMEBUFFER,
                    GL_COLOR_ATTACHMENT0 + i as GLenum,
                    target,
                    color_tex.tex,
                    0,
                );
                color.push(color_tex);
            }

            let mut depth_tex = None;
            if depth || stencil {
                depth_tex = match Texture::new(
                    w,
                    h,
                    multisample,
                    false,
                    0.0,
                    false,
                    if stencil {
                        TextureType::DepthStencil
                    } else {
                        TextureType::Depth
                    },
                    None,
                    filter,
                ) {
                    Some(texture) => Some(texture),
                    None => {
                        return Err(String::from("Could not generate requested depth texture"));
                    }
                };

                glFramebufferTexture2D(
                    GL_FRAMEBUFFER,
                    if stencil {
                        GL_DEPTH_STENCIL_ATTACHMENT
                    } else {
                        GL_DEPTH_ATTACHMENT
                    },
                    target,
                    depth_tex.as_ref().unwrap().tex,
                    0,
                );
            }

            if glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE {
                Err(String::from("Framebuffer failed!"))
            } else {
                Ok(Self {
                    fbo,
                    color,
                    depth: depth_tex,
                    has_stencil: stencil,
                    filter,
                })
            }
        }
    }

    pub fn regen(&mut self, w: i32, h: i32) -> Result<(), String> {
        let new_framebuffer = match Self::new(
            w,
            h,
            self.color.len() as u8,
            self.color[0].is_multisample, // TODO: Error checking
            self.color[0].tex_type == TextureType::HDR,
            self.depth.is_some(),
            self.has_stencil,
            self.filter,
        ) {
            Ok(framebuffer) => framebuffer,
            Err(reason) => {
                return Err(format!(
                    "Failed to create new instance while regenerating framebuffer: {}",
                    reason
                ));
            }
        };

        self.delete();
        *self = new_framebuffer;
        Ok(())
    }

    pub fn bind(&self, mode: FramebufferBind) {
        let color_targets: Vec<GLenum> = self
            .color
            .iter()
            .enumerate()
            .map(|(i, _)| GL_COLOR_ATTACHMENT0 + i as GLenum)
            .collect();

        unsafe {
            glBindFramebuffer(
                match mode {
                    FramebufferBind::Normal => GL_FRAMEBUFFER,
                    FramebufferBind::Read => GL_READ_FRAMEBUFFER,
                    FramebufferBind::Write => GL_DRAW_FRAMEBUFFER,
                },
                self.fbo,
            );

            if mode == FramebufferBind::Normal || mode == FramebufferBind::Write {
                glDrawBuffers(color_targets.len() as i32, color_targets.as_ptr().cast());
            }

            if mode == FramebufferBind::Normal || mode == FramebufferBind::Read {
                glDrawBuffers(color_targets.len() as i32, color_targets.as_ptr().cast());
            }
        }
    }

    pub fn unbind(mode: FramebufferBind) {
        unsafe {
            glBindFramebuffer(
                match mode {
                    FramebufferBind::Normal => GL_FRAMEBUFFER,
                    FramebufferBind::Read => GL_READ_FRAMEBUFFER,
                    FramebufferBind::Write => GL_DRAW_FRAMEBUFFER,
                },
                0,
            )
        }
    }

    pub fn blit_to(&self, other: &Framebuffer) {
        // TODO: Push/pop read/draw buffers?
        self.bind(FramebufferBind::Read);
        other.bind(FramebufferBind::Write);
        for i in 0..self.color.len().min(other.color.len()) {
            unsafe {
                glReadBuffer(GL_COLOR_ATTACHMENT0 + i as GLenum);
                glDrawBuffer(GL_COLOR_ATTACHMENT0 + i as GLenum);
                glBlitFramebuffer(
                    0,
                    0,
                    self.color[i].width,
                    self.color[i].height,
                    0,
                    0,
                    other.color[i].width,
                    other.color[i].height,
                    GL_COLOR_BUFFER_BIT,
                    GL_NEAREST,
                );
            }
        }
    }

    // TODO: Maybe combine this into blit_to()?
    pub fn blit_stencil_to(&self, other: &Framebuffer) -> Result<(), String> {
        if !self.depth.is_some() || !self.has_stencil {
            return Err(String::from("Source has no stencil buffer"));
        }
        if !other.depth.is_some() || !other.has_stencil {
            return Err(String::from("Destination has no stencil buffer"));
        }
        self.bind(FramebufferBind::Read);
        other.bind(FramebufferBind::Write);
        unsafe {
            glBlitFramebuffer(
                0,
                0,
                self.depth.as_ref().unwrap().width,
                self.depth.as_ref().unwrap().height,
                0,
                0,
                other.depth.as_ref().unwrap().width,
                other.depth.as_ref().unwrap().height,
                GL_STENCIL_BUFFER_BIT,
                GL_NEAREST,
            );
        }
        Ok(())
    }

    pub fn delete(&self) {
        for color in &self.color {
            color.delete();
        }
        if let Some(depth) = &self.depth {
            depth.delete();
        }
        unsafe {
            glDeleteFramebuffers(1, &self.fbo);
        }
    }
}
