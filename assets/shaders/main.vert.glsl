#version 330 core
layout(location = 0) in vec3 aPos; // position
layout(location = 1) in vec3 aCol; // color
layout(location = 2) in vec2 aCoords; // uv_coords
layout(location = 3) in vec3 aNormal; // normal

out vec4 vertexColor;
out vec2 texCoords;
out vec3 normal;
out vec3 worldPos;

uniform mat4 transform;
uniform mat4 view_mat;
uniform mat4 projection;

void main() {
    worldPos = vec3(transform * vec4(aPos, 1.0));
    gl_Position = projection * view_mat * transform * vec4(aPos, 1.0);
    vertexColor = vec4(aCol, 1.0);
    texCoords = aCoords;
    normal = normalize(mat3(transpose(inverse(transform))) * aNormal);
}