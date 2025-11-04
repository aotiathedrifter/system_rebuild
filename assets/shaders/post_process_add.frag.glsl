#version 330 core

in vec2 texCoords;

out vec4 FragColor;

uniform sampler2D tex1;
uniform sampler2D tex2;

void main() {
    FragColor = vec4(texture(tex1, texCoords) + texture(tex2, texCoords));
}