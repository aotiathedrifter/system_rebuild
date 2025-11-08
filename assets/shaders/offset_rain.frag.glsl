#version 330 core

in vec2 texCoords;

out vec4 finalColor;

uniform sampler2D tex1;

uniform vec2 viewportSize;
uniform vec2 rainDrops[40];
uniform int numDrops;
uniform float angle;	//Angle drops hit camera
uniform float strength;	//Max sqrt(pixels) to offset by
uniform float size;		//Max range of raindrop

void main() {
	const float pi = 3.1415926535897932384626433832795;

	vec3 texInc = vec3(viewportSize, 0.0);
	vec2 pixelCoords = vec2(texCoords.x * texInc.x, texCoords.y * texInc.y);

	vec2 influence = vec2(0.0, 0.0);
	vec2 offset;
	vec2 dropCoords;
	float len;
	for(int i = 0; i < numDrops; ++i) {
		dropCoords = vec2(rainDrops[i].x * texInc.x * 2.0, rainDrops[i].y * texInc.y);
		offset = pixelCoords - dropCoords;
		float curveHigh = offset.y / (2.1 - abs(offset.x / size));
		float curveLow = offset.y / 2.1 - abs(offset.x / size);
		if(offset.y < 0)
			offset.y = mix(curveLow * 2.0, offset.y, angle);
		else
			offset.y = mix(curveHigh, offset.y, angle);
		len = length(offset);
		if(len <= size) {
			influence += (offset * len) / strength;
		}
	}
	finalColor = vec4(texture(tex1, texCoords + vec2(0.0, 0.0004 * (1.1 - angle))).rgb * 0.998 + vec3(influence, 0.0), 1.0);
}