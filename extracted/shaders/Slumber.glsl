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
       // bottom dark fill gradient
       vec4 gradStart = vec4(vec3(0.125), 1.0);
       vec4 gradEnd  = vec4(vec3(0.258), 0.0);
       // Unlike iOS, don't flip the y-component of staticTexCoord
       float gradCoord = staticTexCoord.y;

       gradCoord = clamp(gradCoord, 0.0, 1.0);
       vec4 gradColor = mix(gradStart, gradEnd, gradCoord);

       vec3 gradBlend = blend(texel, gradColor.rgb);
       float gradOpac = 0.3 * gradColor.a;
       texel.rgb = gradOpac * gradBlend + (1.0 - gradOpac) * texel.rgb;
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
