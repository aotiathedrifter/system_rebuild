#version 330 core
out vec4 FragColor;

in vec2 texCoords;

uniform sampler2D light;
uniform sampler2D emission;
uniform sampler2D albedo;
uniform vec3 ambientLight;

void main() {
    FragColor = vec4(texture(light, texCoords).xyz + texture(emission, texCoords).xyz + texture(albedo, texCoords).xyz * ambientLight, 0.0);
}
