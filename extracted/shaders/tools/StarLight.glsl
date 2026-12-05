precision highp float;

varying vec2 staticTexCoord;
varying vec2 transformedTexCoord;

uniform sampler2D image;
uniform sampler2D cdf;

uniform float u_strength;

vec3 rgb_to_hsv(vec3 c) {
    vec4 K = vec4(0.0, -1.0 / 3.0, 2.0 / 3.0, -1.0);
    vec4 p = c.g < c.b ? vec4(c.bg, K.wz) : vec4(c.gb, K.xy);
    vec4 q = c.r < p.x ? vec4(p.xyw, c.r) : vec4(c.r, p.yzx);

    float d = q.x - min(q.w, q.y);
    float e = 1.0e-10;
    return vec3(abs(q.z + (q.w - q.y) / (6.0 * d + e)), d / (q.x + e), q.x);
}

vec3 hsv_to_rgb(vec3 c) {
    vec4 K = vec4(1.0, 2.0 / 3.0, 1.0 / 3.0, 3.0);
    vec3 p = abs(fract(c.xxx + K.xyz) * 6.0 - K.www);
    return c.z * mix(K.xxx, clamp(p - K.xxx, 0.0, 1.0), c.y);
}

// see: http://en.wikipedia.org/wiki/Adaptive_histogram_equalization
float clahe2D(sampler2D cdfTexture, vec2 coord, float brightness) {
    const float xHalfPix = 0.001953125; // (1.0/256.0)/2.0;
    const float yHalfPix = .03125; // (1.0/16.0)/2.0;
    brightness = brightness + xHalfPix;

    // find the coordinate within the interpolation mesh
    coord = clamp(coord, 0.125, 1.0 - 0.125001) - 0.125;
    coord = coord * (3.0 / (1.0-0.125*2.0));
    vec2 weight = fract(coord);     // the fractional part are our interpolation weights
    coord = floor(coord);           // floor to get the top-right corner

    // compute the 4 corners of the mesh we'll be interpolating
    // tl = top-left, tr = top-right etc
    float tl = float(coord.y*4.0 + coord.x)/16.0 + yHalfPix;
    float tr = float(coord.y*4.0 + coord.x + 1.0)/16.0 + yHalfPix;
    float bl = float((coord.y + 1.0)*4.0 + coord.x)/16.0 + yHalfPix;
    float br = float((coord.y + 1.0)*4.0 + coord.x + 1.0)/16.0 + yHalfPix;

    // obtain the cdf values of the 4 corners
    vec4 b1 = texture2D(cdfTexture, vec2(brightness, tl));
    vec4 b2 = texture2D(cdfTexture, vec2(brightness, tr));
    vec4 b3 = texture2D(cdfTexture, vec2(brightness, bl));
    vec4 b4 = texture2D(cdfTexture, vec2(brightness, br));

    // Commented out for efficiency and subbed in
    //float cdf = cdfColor.r;
    //float cdfMin = cdfColor.b;

    // FIXME: this looks wrong!
    float c1 = ((b1.r - b1.b) / (1.0 - b1.b));
    float c2 = ((b2.r - b2.b) / (1.0 - b2.b));
    float c3 = ((b3.r - b3.b) / (1.0 - b3.b));
    float c4 = ((b4.r - b4.b) / (1.0 - b4.b));

    // linearly interpolate to obtain the final brightness
    float c1_2 = mix(c1, c2, weight.x);
    float c3_4 = mix(c3, c4, weight.x);
    return mix(c1_2, c3_4, weight.y);
}

void main(void)
{
    vec4 texel = texture2D(image, staticTexCoord);

    vec3 hsv = rgb_to_hsv(texel.rgb);
    hsv.z = clahe2D(cdf, staticTexCoord, hsv.z);
    hsv.y = min(hsv.y*1.2, 1.0);
    texel.rgb = mix(texel.rgb, hsv_to_rgb(hsv), u_strength);

    gl_FragColor = texel;
}
