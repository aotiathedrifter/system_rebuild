#version 330 core
out vec4 FragColor;

in vec2 texCoords;

uniform sampler2D screenTexture;
uniform vec3 color;

void main() {
    FragColor = texture(screenTexture, texCoords) * vec4(color, 1.0);
}
