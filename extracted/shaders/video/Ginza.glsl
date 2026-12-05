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
uniform sampler2D map1;
uniform sampler2D map2;

const float hslEpsilon = 0.0001;
 // HSL: Hue, Saturation, Lightness (aka Brightness or HSB)
 vec3 rgbToHsl(vec3 inP) {
     float R = inP.r;
     float G = inP.g;
     float B = inP.b;

     float minVal = min(min(R, G), B);
     float maxVal = max(max(R, G), B);
     float delta = maxVal - minVal;

     float H;
     float S;
     float L = (maxVal + minVal) * 0.5;

     //This is a gray, no chroma
     if (delta < hslEpsilon){
         H = 0.0;
         S = 0.0;
     }
     //Chromatic data
     else {
         if ( L < 0.5 ) {
             S = delta / (maxVal + minVal);
         }
         else {
             S = delta / (2.0 - maxVal - minVal);
         }

         float delR = (((maxVal - R ) / 6.0) + (delta / 2.0)) / delta;
         float delG = (((maxVal - G ) / 6.0) + (delta / 2.0)) / delta;
         float delB = (((maxVal - B ) / 6.0) + (delta / 2.0)) / delta;

         if (R == maxVal){
             H = delB - delG;
         }
         else if (G == maxVal) {
             H = 0.3333333333333333 + delR - delB;
         }
         else if (B == maxVal) {
             H = 0.6666666666666666 + delG - delR;
         }
         if ( H < 0.0 ) {
             H += 1.0;
         }
         if ( H > 1.0 ) {
             H -= 1.0;
         }
     }
     return vec3(H,S,L);
 }

 // helper function for hslToRgb
 float hslHueConversion( float v1, float v2, float vH ) {
     if (vH < 0.0) vH += 1.0;
     if (vH > 1.0) vH -= 1.0;
     if ((6.0 * vH) < 1.0) return (v1 + (v2 - v1) * 6.0 * vH);
     if ((2.0 * vH) < 1.0) return v2;
     if ((3.0 * vH) < 2.0) return (v1 + (v2 - v1) * (0.6666666666666666 - vH) * 6.0);
     return v1;
 }

 vec3 hslToRgb(vec3 inP) {
     float H = inP.r;
     float S = inP.g;
     float L = inP.b;
     float R;
     float G;
     float B;
     // If unsaturated, result is grayscale
     if ( S == 0.0 ) {
         R = L;
         G = L;
         B = L;
     }
     // Otherwise, consider hue and saturation
     else
     {
         float var1;
         float var2;
         if (L < 0.5) {
             var2 = L * (1.0 + S);
         }
         else {
             var2 = (L + S) - (S * L);
         }
         var1 = 2.0 * L - var2;
         R = hslHueConversion(var1, var2, H + 0.3333333333333333);
         G = hslHueConversion(var1, var2, H);
         B = hslHueConversion(var1, var2, H - 0.3333333333333333);
     }
     return vec3(R,G,B);
 }


vec4 filter(vec4 color)
{
    vec3 texel = color.rgb;

    texel.r = texture2D(map1, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(map1, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(map1, vec2(texel.b, 0.5)).b;

    vec3 hsv = rgbToHsl(texel);
    vec3 boosted = hslToRgb(vec3(hsv[0], min(hsv[1] * 1.16, 1.0), min(hsv[2]*1.06, 1.0)));

    texel.r = texel.r * 0.309 + boosted.r * (1.0 - 0.309);
    texel.g = texel.g * 0.609 + boosted.g * (1.0 - 0.609);
    texel.b = texel.b * 0.082 + boosted.b * (1.0 - 0.082);

    texel.r = texture2D(map2, vec2(texel.r, 0.5)).r;
    texel.g = texture2D(map2, vec2(texel.g, 0.5)).g;
    texel.b = texture2D(map2, vec2(texel.b, 0.5)).b;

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
