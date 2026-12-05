precision highp float;

varying vec2 staticTexCoord;

uniform sampler2D image;
uniform vec2 origin;
uniform int blurMode;
uniform float outerRadius;
uniform float theta;

uniform float dimension; // 1.0 / dimension
uniform vec2 blurVector; // Direction vertically or horizontally

// This version of the shader is for phones that do not support while loops.
// We used a fixed number of loop iterations and use an if condition to determine
// whether or not to add to the blur. This will perform worse, unfortunately, than
// the form in which it was originally written.

void main() {
    float cumulative = 0.0;
    float pixelWidth = 1.0 / dimension;
    float sigma = dimension / 352.0 * 2.1;
    float threshold = 0.05;
    vec2 offset = vec2(0.0);
    vec3 incrementalGaussian;
    vec4 avgValue = vec4(0.0);

    float d;
    if (blurMode == 0) {
        vec2 normal = vec2(sin(theta), -cos(theta));
        d = abs(dot(staticTexCoord - origin, normal) / sqrt(dot(normal, normal)));
    } else {
        d = distance(origin, staticTexCoord);
    }

    float b = clamp(d / outerRadius, 0.0, 1.0);
    sigma *= b;

    vec4 texel = texture2D(image, staticTexCoord);

    if(sigma < 0.01){
        gl_FragColor = texel;
    } else {
        // Using a forward differencing technique.
        incrementalGaussian.x = 1.0 / (2.506628014 * sigma); // two pi
        incrementalGaussian.y = exp(-0.5 / pow(sigma, 2.0));
        incrementalGaussian.z = incrementalGaussian.y * incrementalGaussian.y;

        // Center Pixel
        avgValue += texel * incrementalGaussian.x;
        cumulative += incrementalGaussian.x;

        // Surrounding pixels
        float index = 1.0;

        // An image of dimension 2048 will execute this loop at most 12 times for a single pixel
        for (int i = 0; i < 12; i++) {
            if(cumulative < (1.0 - threshold)) {
                // Left Pixel
                incrementalGaussian.xy *= incrementalGaussian.yz;
                vec3 left = incrementalGaussian;

                // Right Pixel
                incrementalGaussian.xy *= incrementalGaussian.yz;
                vec3 right = incrementalGaussian;

                // Calculate sampling offsets between the two pixels
                float weight = left.x + right.x;
                cumulative += (2.0 * weight);

                float offsetMultiple = right.x / weight + index;
                offset = blurVector * (pixelWidth * offsetMultiple);
                avgValue += texture2D(image, staticTexCoord - offset) * weight;
                avgValue += texture2D(image, staticTexCoord + offset) * weight;

                index += 2.0;
            }
        }

        gl_FragColor = avgValue/cumulative;
    }

}
