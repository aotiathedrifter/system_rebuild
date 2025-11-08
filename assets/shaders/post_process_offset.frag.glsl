#version 330 core

in vec2 texCoords;

out vec4 finalColor;

uniform sampler2D tex1;
uniform sampler2D tex2;

void main() {
	vec2 offset = texture(tex2, texCoords).xy;
	float len = length(offset) * 0.15;
	finalColor = vec4(texture(tex1, texCoords + offset)) + vec4(len * 0.75, len * 0.8, len, 1.0);
}