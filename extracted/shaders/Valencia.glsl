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
uniform sampler2D gradient_map;

mat3 saturateMatrix = mat3(
    1.1402,
    -0.0598,
    -0.061,
    -0.1174,
    1.0826,
    -0.1186,
    -0.0228,
    -0.0228,
    1.1772);

vec3 lumaCoeffs = vec3(.3, .59, .11);

vec4 filter(vec4 color)
{

    vec3 texel = color.rgb;

    texel = OVERLAY_RGB(texel, map);

    texel = saturateMatrix * texel;
    float luma = dot(lumaCoeffs, texel);
    texel = vec3(
         texture2D(gradient_map, vec2(luma, texel.r)).r,
         texture2D(gradient_map, vec2(luma, texel.g)).g,
         texture2D(gradient_map, vec2(luma, texel.b)).b);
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
