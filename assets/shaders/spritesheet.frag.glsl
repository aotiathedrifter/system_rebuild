#version 330 core
out vec4 FragColor;

in vec2 texCoords;

uniform sampler2D spritesheet;
uniform int tile = 0;
uniform vec3 color;

void main() {
    int tiles_x = 16;
    int tiles_y = 16;
    vec2 sprite_coords = vec2((texCoords.x * 0.99 + 0.005 + float(tile % tiles_x)) / float(tiles_x), 1.0 - (1.0 - (texCoords.y * 0.99 + 0.005)) / float(tiles_y) - float(tile / tiles_x) / float(tiles_y));// (texCoords.y * 0.99 + 0.005));// - float(tiles_y - (tile / tiles_x)) / float(tiles_y)));// / float(tiles_y));
    vec3 textured = texture(spritesheet, sprite_coords).xyz;
    if(textured.x < 0.2) {
        discard;
    }
    FragColor = vec4(textured * color, 1.0);
}
