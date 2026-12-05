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
uniform sampler2D glowMap;
uniform sampler2D overlayMap;
uniform sampler2D vignette;
uniform sampler2D softLightMap;
uniform sampler2D borderTexture;
uniform sampler2D map;

// Psuedo-random function often used to introduce noise into GL Shaders
// See http://stackoverflow.com/questions/12964279/whats-the-origin-of-this-glsl-rand-one-liner
float rand(vec2 co){
    return fract(sin(dot(co.xy ,vec2(12.9898,78.233))) * 43758.5453);
}

vec4 filter(vec4 color) {

    // VIDEO_MODE is filled in by preProcessShaderSource()
    const bool videoMode = VIDEO_MODE;

    vec3 texel = color.rgb;

    // Desaturate
    texel = vec3(dot(texel, vec3(.299, .587, .114)));

    if (!videoMode) {
      // Overlay the glow map
      vec3 glowMapTexel = texture2D(glowMap, staticTexCoord).rgb;
      // Ensure that noise is applied consistently across images larger than 640x640
      // This keeps results consistent with our previous behaviour of adding noise in the resource
      float x = floor(staticTexCoord.x * DEFAULT_UPLOAD_SIZE) / DEFAULT_UPLOAD_SIZE;
      float y = floor(staticTexCoord.y * DEFAULT_UPLOAD_SIZE) / DEFAULT_UPLOAD_SIZE;

      float noise = rand(vec2(x, y));
      noise = (((noise * 8.0) - 4.0) / 256.0);

      glowMapTexel.r = glowMapTexel.r + noise;
      glowMapTexel.g = glowMapTexel.g + noise;
      glowMapTexel.b = glowMapTexel.b + noise;

      texel = OVERLAY_2D_SAMPLE(glowMapTexel, texel, overlayMap);
      IG_VEC3_LOW_END_DEVICE_FIX(texel);

      // Soft light the vignette
      vec3 vignetteTexel = texture2D(vignette, staticTexCoord).rgb;

      // Add the border, if necessary
      vec3 borderShade = vec3(0.0,0.0,0.0);

      // Only apply border to the edge pixels, within 20/1024 (0.01953125) of the image's edge
      // This constant cooresponds to a 20 pixel border in the original 1024x1024 assets (lenardot)
      // left edge
      if (staticTexCoord.x <= 0.01953125) {
          float normalized = staticTexCoord.x / 0.01953125;
          borderShade += texture2D(borderTexture, vec2(normalized, 0.5)).rgb;
      }
      // right edge
      if (staticTexCoord.x >= 0.98046875) {
          float normalized = (1.0 - staticTexCoord.x) / 0.01953125;
          borderShade += texture2D(borderTexture, vec2(normalized, 0.5)).rgb;
      }
      // bottom edge
      if (staticTexCoord.y <= 0.01953125) {
          float normalized = staticTexCoord.y / 0.01953125;
          borderShade += texture2D(borderTexture, vec2(normalized, 0.5)).rgb;
      }
      // top edge
      if (staticTexCoord.y >= 0.98046875) {
          float normalized = (1.0 - staticTexCoord.y) / 0.01953125;
          borderShade += texture2D(borderTexture, vec2(normalized, 0.5)).rgb;
      }

      vignetteTexel.r = vignetteTexel.r + borderShade.r;
      vignetteTexel.g = vignetteTexel.g + borderShade.g;
      vignetteTexel.b = vignetteTexel.b + borderShade.b;

      texel = OVERLAY_2D_SAMPLE(vignetteTexel, texel, softLightMap);
    }

    IG_VEC3_LOW_END_DEVICE_FIX(texel);

    // Curves
    vec2 lookup;
    lookup.y = 0.5;
    lookup.x = texel.r; // Can do only one lookup because it's monochromatic at this pt. r=g=b
    texel = texture2D(map, lookup).rgb;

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
