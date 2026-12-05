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
uniform sampler2D tonemap;
uniform sampler2D levels;

vec4 filter(vec4 color)
{
    vec3 texel = color.rgb;

    // look up luma map and do slight luma adjust
    float luma = dot(vec3(0.2126, 0.7152, 0.0722), texel);
    float adjustCoeff = texture2D(tonemap, vec2(luma, 0.5)).r;
    float diff = 1.0 + adjustCoeff - luma;
    texel = mix(texel, texel * diff, 0.5);

    // levels 2
    texel.r = texture2D(levels, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(levels, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(levels, vec2(texel.b, 0.5)).b;

    // slight saturation boost
    vec3 lumaFinal = vec3(dot(vec3(0.2126, 0.7152, 0.0722), texel));
    texel = mix(texel, lumaFinal, -0.1);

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
