#extension GL_OES_EGL_image_external : require

precision mediump float;
uniform samplerExternalOES image;
varying vec2 transformedTexCoord;

void main() {
    gl_FragColor = texture2D(image, transformedTexCoord);
}
