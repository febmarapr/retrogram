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
uniform sampler2D edge_burn;
uniform sampler2D gradient_map;
uniform sampler2D soft_light_map;

vec4 filter(vec4 color)
{
    // VIDEO_MODE is filled in by preProcessShaderSource()
    const bool videoMode = VIDEO_MODE;

    vec3 texel = color.rgb;

    if (!videoMode) {
      vec3 edge = texture2D(edge_burn, staticTexCoord).rgb;
      texel = texel * edge;
    }

    texel = OVERLAY_RGB(texel, map);

    vec3 luma = vec3(.30, .59, .11);
    vec3 gradSample = texture2D(gradient_map, vec2(dot(luma, texel), .5)).rgb;
    vec3 final = OVERLAY_2D_SAMPLE(texel, gradSample, soft_light_map);

    vec3 metalSample = videoMode ? vec3(0.5) : texture2D(metal, staticTexCoord).rgb;
    vec3 metaled = OVERLAY_2D_SAMPLE(final, metalSample, soft_light_map);

    return vec4(metaled, 1.0);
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
