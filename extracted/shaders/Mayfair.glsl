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
uniform sampler2D glowField;
uniform sampler2D overlay;
uniform sampler2D colorOverlay;

float rand(vec2 co){
    return fract(sin(dot(co.xy ,vec2(12.9898,78.233))) * 43758.5453);
}

vec4 filter(vec4 color) {

    // VIDEO_MODE is filled in by preProcessShaderSource()
    const bool videoMode = VIDEO_MODE;

    vec3 texel = color.rgb;

    // saturation

    float luma = dot(texel, vec3(0.2125, 0.7154, 0.0721));
    texel = mix(vec3(luma), texel, 1.2);

    // curves
    texel = OVERLAY_1D(texel, map);
    IG_VEC3_LOW_END_DEVICE_FIX(texel);

    // glow with noise

    if (!videoMode) {
      vec3 glowFieldTexel = texture2D(glowField, staticTexCoord).rgb;

      // Ensure that noise is applied consistently across images larger than 640x640
      // This keeps results consistent with our previous behaviour of adding noise in the resource
      float x = floor(staticTexCoord.x * DEFAULT_UPLOAD_SIZE) / DEFAULT_UPLOAD_SIZE;
      float y = floor(staticTexCoord.y * DEFAULT_UPLOAD_SIZE) / DEFAULT_UPLOAD_SIZE;
      float noise = rand(vec2(x, y));
      noise = (((noise * 10.0) - 5.0) / 256.0);

      glowFieldTexel.r = glowFieldTexel.r + noise;
      glowFieldTexel.g = glowFieldTexel.g + noise;
      glowFieldTexel.b = glowFieldTexel.b + noise;

      texel = OVERLAY_2D_SAMPLE(texel, glowFieldTexel, overlay);
    }

    IG_VEC3_LOW_END_DEVICE_FIX(texel);

    // color

    texel = OVERLAY_1D(texel, colorOverlay);

    // done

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
