#version 330 core
layout(location = 0) in vec3 aPos; // position
layout(location = 2) in vec2 aCoords; // uv_coords

out vec2 texCoords;

void main() {
    // TODO: update plane data to avoid this weird rearranging
    gl_Position = vec4(-aPos.x, aPos.z, 0.0, 1.0);
    texCoords = vec2(1.0 - aCoords.x, aCoords.y);
}
