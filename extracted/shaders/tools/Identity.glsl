precision highp float;

varying vec2 transformedTexCoord;

uniform sampler2D image;

void main(void)
{
    gl_FragColor = texture2D(image, transformedTexCoord);
}
