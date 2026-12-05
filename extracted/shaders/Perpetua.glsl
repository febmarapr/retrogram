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
uniform sampler2D overlay_map;

LOAD_LIBRARY(ColorMapShared);
LOAD_LIBRARY(BlendOverlayShared);

vec4 filter(vec4 color)
{
    vec3 texel = color.rgb;
    texel = ig_texture3D(texel);
    IG_VEC3_LOW_END_DEVICE_FIX(texel);

    {
        // Unlike iOS, flip the y component of staticTextCoord
        vec3 grain = texture2D(overlay_map, vec2(staticTexCoord.x, 1.0 - staticTexCoord.y)).rgb;
        vec3 grained = blend(texel, grain);
        texel.rgb = mix(texel.rgb, grained, 0.35);
    }
    IG_VEC3_LOW_END_DEVICE_FIX(texel);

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
