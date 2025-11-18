#version 330 core
layout(location = 0) in vec3 aPos; // position
layout(location = 1) in vec3 aCol; // color
layout(location = 2) in vec2 aCoords; // uv_coords

uniform float aspect;
uniform float scale;
uniform mat4 transform;

out vec3 vertColor;
out vec2 texCoords;

void main() {
    vec3 worldPos = vec3(transform * vec4(aPos, 1.0));
    gl_Position = vec4(worldPos.x * scale / aspect, -worldPos.z * scale, worldPos.y, 1.0);
    vertColor = aCol;
    texCoords = vec2(aCoords.x, 1.0 - aCoords.y);
}
