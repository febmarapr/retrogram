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
uniform sampler2D metal;
uniform sampler2D color_shift_map;
uniform sampler2D overlay_map;
uniform sampler2D soft_light_map;

vec4 filter(vec4 color)
{

    // VIDEO_MODE is filled in by preProcessShaderSource()
    const bool videoMode = VIDEO_MODE;

    vec2 red, green, blue, tc, lookup, staticTexInv;
    vec3 texel, metalSample;
    float d;

    texel = color.rgb;
    // Flip the y-component of staticTexCoord to match iOS
    staticTexInv = vec2(staticTexCoord.x, (1.0 - staticTexCoord.y));

    if (!videoMode) {
      metalSample = texture2D(metal, staticTexInv).rgb;

      lookup.x = metalSample.r;
      lookup.y = texel.r;
      texel.r = texture2D(soft_light_map, lookup).r;
      lookup.x = metalSample.g;
      lookup.y = texel.g;
      texel.g = texture2D(soft_light_map, lookup).g;
      lookup.x = metalSample.b;
      lookup.y = texel.b;
      texel.b = texture2D(soft_light_map, lookup).b;
    }

    IG_VEC3_LOW_END_DEVICE_FIX(texel);  // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    texel = OVERLAY_1D(texel, map);
    IG_VEC3_LOW_END_DEVICE_FIX(texel); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    if (!videoMode) {
      vec2 tc = (2.0 * staticTexCoord) - 1.0;
      float d = dot(tc, tc);
      texel = OVERLAY_2D(texel, d, overlay_map);
    }

    IG_VEC3_LOW_END_DEVICE_FIX(texel); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

    texel = OVERLAY_1D(texel, color_shift_map);

    IG_VEC3_LOW_END_DEVICE_FIX(texel); // what's this?? see https://gist.github.com/80cc903b2824967ecdfc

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
