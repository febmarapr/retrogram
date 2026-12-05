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
uniform sampler2D curves_map;
uniform sampler2D vignette_map_plus_darker;
uniform sampler2D overlay_map;
uniform sampler2D blowout_map;

const mat3 saturate = mat3(
                           1.210300,
                           -0.089700,
                           -0.091000,
                           -0.176100,
                           1.123900,
                           -0.177400,
                           -0.034200,
                           -0.034200,
                           1.265800);
const vec3 rgbPrime = vec3(0.25098, 0.14640522, 0.0);
const vec3 desaturate = vec3(.3, .59, .11);

vec4 filter(vec4 color) {

    // VIDEO_MODE is filled in by preProcessShaderSource()
    const bool videoMode = VIDEO_MODE;

    vec3 texel = color.rgb;
    // Flip the y-coordinate of statictexCoord to match iOS
    vec2 staticTexInv = vec2(staticTexCoord.x, 1.0 - staticTexCoord.y);

    texel = OVERLAY_1D(texel, curves_map);
    IG_VEC3_LOW_END_DEVICE_FIX(texel); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    vec3 result = texture2D(overlay_map, vec2(dot(desaturate, texel), 0.5)).rgb;
    IG_VEC3_LOW_END_DEVICE_FIX(result);

    texel = saturate * mix(texel, result, .5);
    IG_VEC3_LOW_END_DEVICE_FIX(texel); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    vec2 tc = (2.0 * staticTexInv) - 1.0;
    float d = videoMode ? 0.4 : dot(tc, tc);

    vec3 sampled = OVERLAY_1D(texel, vignette_map_plus_darker);
    IG_VEC3_LOW_END_DEVICE_FIX(sampled); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    float value = smoothstep(0.0, 1.25, pow(d, 1.35)/1.65);
    texel = mix(texel, sampled, value);

    IG_VEC3_LOW_END_DEVICE_FIX(texel); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    sampled = OVERLAY_1D(texel, blowout_map);
    IG_VEC3_LOW_END_DEVICE_FIX(sampled); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    texel = mix(sampled, texel, value);

    IG_VEC3_LOW_END_DEVICE_FIX(texel); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    texel = OVERLAY_1D(texel, map);
    vec4 final = vec4(texel.rgb, 1.0);
    IG_VEC4_LOW_END_DEVICE_FIX(final); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    return final;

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
