#version 330 core

in vec2 texCoords;

out vec4 FragColor;

uniform sampler2D tex;
uniform float exposureAdd;
uniform float exposureMul;

void main() {
    vec4 color = (texture(tex, texCoords) + exposureAdd) * exposureMul;

    if(color.r < 0.0)
        color.r = 0.0;
    if(color.g < 0.0)
        color.g = 0.0;
    if(color.b < 0.0)
        color.b = 0.0;
    if(color.a < 0.0)
        color.a = 0.0;

    FragColor = vec4(color);
}