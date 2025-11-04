#version 330 core
out vec4 FragColor;

in vec2 texCoords;

uniform sampler2D screenTexture;
uniform vec3 color;

void main() {
    vec4 new_color = texture(screenTexture, texCoords /*+ vec2(cos(time * 4.0 + texCoords.y * 80.0) * 0.006, 0.0)*/) * vec4(color, 1.0);
    FragColor = vec4(mod(abs(new_color.x), 1.001), mod(abs(new_color.y), 1.001), mod(abs(new_color.z), 1.001), 1.0);
}
