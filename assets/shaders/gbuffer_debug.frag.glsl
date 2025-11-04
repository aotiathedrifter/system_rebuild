#version 330 core
out vec4 FragColor;

in vec2 texCoords;

uniform sampler2D screenTexture;
uniform sampler2D screenTexture2;
uniform float time;

void main() {
    FragColor = mix(texture(screenTexture, texCoords), texture(screenTexture2, texCoords), texCoords.x > 0.5 ? 1.0 : 0.0 /*cos(time) * 0.5 + 0.5*/);
}
