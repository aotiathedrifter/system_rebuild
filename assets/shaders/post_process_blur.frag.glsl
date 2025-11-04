#version 330 core

in vec2 texCoords;

out vec4 FragColor;

uniform sampler2D tex;
uniform vec2 viewportSize;
uniform float blurSize;
uniform int blurHorizontal;
uniform float pixelScalar;

void main() {
    if(blurSize == 0.0) {
        FragColor = vec4(texture(tex, texCoords));
    } else {
        const float pi = 3.1415926535897932384626433832795;
        const float e = 2.7182818284590452353602874713527;
        float coefficient = 1.0 / (sqrt(2.0 * pi * (blurSize * blurSize)));
        float divisor = 2.0 * blurSize * blurSize;

        vec3 texInc = vec3(1.0 / viewportSize, 0.0) * pixelScalar;
        int iters = int(ceil(3 * blurSize));

        vec4 colorAccum;
        float blurAccum;
        vec4 texSample;

        for(int i = -iters; i < iters; ++i) {
            float blurFactor = float(coefficient) * pow(e, -((i * i) / divisor));
            texSample = texture(tex, texCoords + vec2(texInc.x * i * blurHorizontal, texInc.y * i * (1 - blurHorizontal)));
            blurAccum += blurFactor;
            colorAccum += texSample * blurFactor;
        }

        FragColor = vec4(colorAccum / blurAccum);
        FragColor *= 0.9;
    }
}