precision highp float;

varying vec2 staticTexCoord;

uniform sampler2D image;
uniform vec2 origin;
uniform int blurMode;
uniform float outerRadius;
uniform float theta;

uniform float dimFactor;

void main(void) {
    float d;
    if (blurMode == 0) {
        vec2 normal = vec2(sin(theta), -cos(theta));
        d = abs(dot(staticTexCoord - origin, normal) / sqrt(dot(normal, normal)));
    } else {
        d = distance(origin, staticTexCoord);
    }
    float b = clamp(d / outerRadius, 0.0, 1.0);
    vec4 texel = texture2D(image, staticTexCoord);
    gl_FragColor = mix(texel, mix(texel, vec4(1.0), dimFactor), clamp(b * 4.0 - 0.5, 0.0, 1.0));
}
