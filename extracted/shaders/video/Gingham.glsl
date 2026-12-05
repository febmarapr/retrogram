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
uniform sampler2D mapLgg;

vec4 filter(vec4 color)
{
    vec3 texel = color.rgb;

    // exposure adjust B'=B*2^(EV/2.2), EV = 0.4
    texel = min(texel * 1.1343, vec3(1.0));

    // apply curves
    texel.r = texture2D(map, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(map, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(map, vec2(texel.b, 0.5)).b;

    // color effects on shadows:
    vec3 shadowColor = vec3(0.956862, 0.0, 0.83529);
    float luma = dot(vec3(0.309, 0.609, 0.082), texel);
    vec3 shadowBlend = 2.0 * shadowColor * texel;
    float shadowAmount = 0.6 * max(0.0, (1.0 - 4.0 * luma));
    texel = mix(texel, shadowBlend, shadowAmount);

    // apply map for lift-gamma-gain + ranged saturation
    // by applying less lgg (desaturating) to shadows
    vec3 lgg;
    lgg.r = texture2D(mapLgg, vec2(texel.r, 0.5)).r;
    lgg.g = texture2D(mapLgg, vec2(texel.g, 0.5)).g;
    lgg.b = texture2D(mapLgg, vec2(texel.b, 0.5)).b;
    texel = mix(texel, lgg, min(1.0, 0.8 + luma));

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
