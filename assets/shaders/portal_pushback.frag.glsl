#version 330 core

out vec4 FragColor;

uniform vec3 clearColor;

void main() {
    FragColor = vec4(clearColor, 1.0);
    gl_FragDepth = 1.0;
}