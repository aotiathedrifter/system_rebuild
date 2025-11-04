#version 330 core
out vec4 FragColor;

in vec2 texCoords;

uniform sampler2D position;
uniform sampler2D normal;
uniform sampler2D albedo;
uniform vec3 lightPos;
uniform float lightRadius;
uniform float lightStrength;
uniform vec3 lightColor;

void main() {
    vec3 fragPos = texture(position, texCoords).xyz;
    vec3 fragNorm = texture(normal, texCoords).xyz;
    vec4 fragCol = texture(albedo, texCoords);

    vec3 lightVec = lightPos - fragPos;
    float lightDist = length(lightVec);
    vec3 lightDir = lightVec / lightDist;
    float diffuse = max(dot(fragNorm, lightDir), 0.0);
    float atten = (abs(lightDist) * abs(lightDist)) / (lightRadius * lightRadius);
    atten = max(0.0, 1.0 - atten);
    atten = atten * atten * lightStrength;
    FragColor = vec4(fragCol.xyz * (lightColor * diffuse * atten), 1.0);
}
