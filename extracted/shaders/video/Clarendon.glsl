precision highp float;

varying vec2 staticTexCoord;
varying vec2 transformedTexCoord;

uniform sampler2D image;
uniform float u_filterStrength;
uniform float u_max;
uniform float u_min;

const float DEFAULT_UPLOAD_SIZE = 640.0;

#ifdef LOW_END
uniform sampler2D noop;
uniform float brightness_correction_mult;
uniform float brightness_correction_add;
#endif
uniform sampler2D map;
uniform sampler2D map2;

vec4 filter(vec4 color)
{
    vec3 texel = color.rgb;

    // apply lgg curves
    texel.r = texture2D(map, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(map, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(map, vec2(texel.b, 0.5)).b;

    // darken shadows + saturation
    float luma = dot(vec3(0.2126, 0.7152, 0.0722), texel);
    float shadowCoeff = 0.35 * max(0.0, 1.0 - luma);
    texel = mix(texel, max(vec3(0.0), 2.0 * texel - 1.0), shadowCoeff);
    texel = mix(texel, vec3(luma), -0.3);

    // apply color curves
    texel.r = texture2D(map2, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(map2, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(map2, vec2(texel.b, 0.5)).b;

    return vec4(texel, 1.0);
}void main()
{
    vec4 color = texture2D(image, transformedTexCoord);
#ifdef LOW_END
    color.rgb *= brightness_correction_mult;
    color.rgb += brightness_correction_add;
    color.rgb = max(color.rgb,0.0);
    color.rgb = min(color.rgb,1.0);
#endif
    if ((u_min <= gl_FragCoord.x) && (gl_FragCoord.x < u_max)) {
        gl_FragColor = color * (1.0 - u_filterStrength) + filter(color) * u_filterStrength;
    } else {
        gl_FragColor = color;
    }
}
