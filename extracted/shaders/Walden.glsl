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
uniform sampler2D vignette_map;

vec4 filter(vec4 color)
{

    // VIDEO_MODE is filled in by preProcessShaderSource()
    const bool videoMode = VIDEO_MODE;

    vec3 texel = color.rgb;

    texel = OVERLAY_RGB(texel, map);

    float d;
    if (!videoMode) {
      vec2 tc = (2.0 * staticTexCoord) - 1.0;
      d = dot(tc, tc);
    } else {
      d = 0.6;
    }

    texel = OVERLAY_2D(texel, d, vignette_map);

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
