#version 330 core
layout(location = 0) out vec4 FragColor;
layout(location = 1) out vec4 NormalColor;
layout(location = 2) out vec4 AlbedoColor;
layout(location = 3) out vec4 EmitColor;

in vec4 vertexColor;
in vec2 texCoords;
in vec3 normal;
in vec3 worldPos;

uniform vec3 objColor;
uniform vec3 emitColor;
uniform sampler2D albedoTexture;
uniform vec3 clipPos;
uniform vec3 clipNormal;

void main() {
    vec3 planeDiff = normalize(worldPos - clipPos);
    float planeDot = dot(planeDiff, clipNormal);
    if(planeDot < 0) {
        discard;
    }

    FragColor = vec4(worldPos, 1.0);
    NormalColor = vec4(gl_FrontFacing ? normal : -normal, 1.0);
    vec4 texColor = texture(albedoTexture, texCoords);
    AlbedoColor = texColor * vertexColor * vec4(objColor, 1.0);
    EmitColor = vec4(emitColor, 1.0);
}
