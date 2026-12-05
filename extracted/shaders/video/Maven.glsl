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
uniform sampler2D map1;
uniform sampler2D map2;

vec4 filter(vec4 color)
{
    vec3 texel = color.rgb;

    vec3 original = texel;

    // saturation boost
    float luma = dot(vec3(0.2126, 0.7152, 0.0722), texel);
    texel = mix(texel, vec3(luma), -0.17);

    // contrast boost - darken shadows
    texel = mix(texel, texel * vec3(0.5, 0.3, 0.3), 0.8 * (1.0 - luma));
    // slight boost to highlights
    texel = min(mix(texel, texel * vec3(1.18, 1.15, 1.1), max(0.0, luma - 0.5)), vec3(1.0));

    // apply curves
    texel.r = texture2D(map1, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(map1, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(map1, vec2(texel.b, 0.5)).b;

    // apply curves2
    texel.r = texture2D(map2, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(map2, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(map2, vec2(texel.b, 0.5)).b;

    // tone down
    texel = mix(texel, original, 0.1);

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
