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

vec4 filter(vec4 color)
{
    vec3 texel = color.rgb;

    // Exposure adjust B'=B*2^(EV/2.2), EV = 0.5
    texel = min(texel * 1.1, vec3(1.0));

    // apply curves for map and lift-gamma-gain
    texel.r = texture2D(map, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(map, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(map, vec2(texel.b, 0.5)).b;

    // color effects on shadows and highlights:
    // screen blend shadows under around 0.3 luma
    // linear blend highlights [1.0, 0.105] luma
    vec3 highlightColor = vec3(1.0, 1.0, 0.043137);
    vec3 shadowColor = vec3(0.97254, 0.486274, 0.0313725);
    float luma = dot(vec3(0.309, 0.609, 0.082), texel);
    vec3 shadowBlend = 1.0 - (1.0 - shadowColor) * (1.0 - texel);
    vec3 highlightBlend = highlightColor + 2.0 * texel - 1.0;
    float highlightAmount = 0.008 * (luma - 0.15);
    float shadowAmount = 0.07 * max(0.0, (1.0 - 3.0 * luma));
    texel = mix(mix(texel, highlightBlend, highlightAmount), shadowBlend, shadowAmount);

    // final saturation pass
    texel = mix(texel, vec3(luma), -0.225);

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
