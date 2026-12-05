precision mediump float;
uniform sampler2D image;
varying vec2 transformedTexCoord;

const mat3 yuv_convert = mat3(vec3(0.299, -0.14713, 0.615), vec3(0.587, -0.28886, -0.51499), vec3(0.114, 0.436, -0.10001));
const vec3 yuv_add = vec3(0.0625, 0.5, 0.5);

void main() {
    vec4 color = texture2D(image, transformedTexCoord);
    gl_FragColor.rgb = (yuv_convert * color.rgb) + yuv_add;
    gl_FragColor.a = color.a;

}
