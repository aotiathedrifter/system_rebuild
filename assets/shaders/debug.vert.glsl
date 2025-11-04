#version 330 core
layout(location = 0) in vec3 aPos; // position

uniform float aspect;
uniform float scale;
uniform mat4 transform;

void main() {
    vec3 worldPos = vec3(transform * vec4(aPos, 1.0));
    gl_Position = vec4(worldPos.x * scale / aspect, -worldPos.z * scale, 0.0, 1.0);
}
