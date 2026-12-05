precision highp float;

varying vec2 staticTexCoord;
varying vec2 transformedTexCoord;

uniform sampler2D image;
uniform sampler2D localLaplacian;

uniform float u_strength;

void main(void)
{
    vec4 texel = texture2D(image, staticTexCoord);
    vec4 laplacianDiff = texture2D(localLaplacian, staticTexCoord);

    vec3 laplacianSum = clamp(texel.rgb + (laplacianDiff.rgb - 0.5), 0.0, 1.0);
    texel.rgb = mix(texel.rgb, laplacianSum, u_strength);

    gl_FragColor = texel;
}
