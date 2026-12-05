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
uniform sampler2D luma_map;
uniform sampler2D screen_map;
uniform sampler2D blowout_map;
uniform sampler2D contrast_map;

const mat3 saturateMatrix = mat3(
       1.105150,
       -0.044850,
       -0.046000,
       -0.088050,
       1.061950,
       -0.089200,
       -0.017100,
       -0.017100,
       1.132900);

const vec3 luma = vec3(0.3, 0.59, 0.11);

vec4 filter(vec4 color)
{
    // VIDEO_MODE is filled in by preProcessShaderSource()
    const bool videoMode = VIDEO_MODE;
    vec3 texel = color.rgb;

    texel = OVERLAY_1D(texel, map);
    texel = saturateMatrix * texel;

    vec2 tc = (2.0 * staticTexCoord) - 1.0;
    float d = videoMode ? 0.3 : dot(tc, tc);
    vec3 sampled = OVERLAY_1D(texel, blowout_map);
    float value = smoothstep(0.0, 1.0, d);
    texel = mix(sampled, texel, value);

    texel = OVERLAY_1D(texel, contrast_map);
    texel = mix(texture2D(luma_map, vec2(dot(texel, luma), 0.5)).rgb, texel, 0.5);

    texel = OVERLAY_1D(texel, screen_map);

    return vec4(texel, 1.0);
}
void main()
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
