
precision highp float;
precision highp int;

varying vec2 transformedTexCoord;

uniform sampler2D image;

uniform int srcWidth;
uniform float scale; // scale = srcWidth / dstWidth;
uniform float lanczosFactor;
uniform float srcLanczosFactor; // srcLanczosFactor = lanczosFactor * scale;

float clean(float t)
{
  const float EPSILON = .0000125;
  if (abs(t) < EPSILON) {
    return 0.0;
  } else {
    return t;
  }
}

float lanczosFunc(float x, float a)
{
    const float SINC_EPSILON = 0.001;
    const float INVERSE_6 = 1.0/6.0;
    const float INVERSE_120 = 1.0/120.0;
    const float M_PI = 3.14159265;

    x = abs(x);

    if (x < a) {
        if (x < SINC_EPSILON) {
            return (1.0 + x*x*(-INVERSE_6 + x*x*INVERSE_120));
        } else {
            float pi_x = x * M_PI;
            float result = a * sin(pi_x) * sin(pi_x/a) / (pi_x * pi_x);
            return clean(result);
        }
    } else {
        return 0.0;
    }
}

vec4 LanczosX(sampler2D image, vec2 texCoord) {

    float srcColFp = texCoord.x * float(srcWidth);

    float srcLeftLimitFp = srcColFp - srcLanczosFactor;
    float srcLeftColFp = ceil(srcLeftLimitFp - 0.5) + 0.5;

    float srcRightLimitFp = srcColFp + srcLanczosFactor;
    float srcRightColFp = floor(srcRightLimitFp - 0.5) + 0.5;

    //  int left = max(int(srcLeftColFp), 0);
		int left = int(srcLeftColFp);
		left = (left >= 0) ? left : 0;

    //  int right = min(int(srcRightColFp), srcWidth - 1);
		int right = int(srcRightColFp);
		int maxRight = srcWidth - 1;
		right = (right <= maxRight) ? right : maxRight;

    vec3 contrib = vec3(0.0, 0.0, 0.0);
		float weights = 0.0;

    for (int col = left; col <= right; col+=2)
    {
        float colFp = float(col) + 0.5;
        float distance = abs(srcColFp - colFp);
        distance /= scale;

        float coeff = lanczosFunc(distance, lanczosFactor);
        weights += coeff;

        vec2 srcTexCoord = vec2(colFp/float(srcWidth), texCoord.y);
        vec4 texel = texture2D(image, srcTexCoord);
        contrib += coeff * texel.rgb;
    }
    for (int col = left+1; col <= right; col+=2)
    {
        float colFp = float(col) + 0.5;
        float distance = abs(srcColFp - colFp);
        distance /= scale;

        float coeff = lanczosFunc(distance, lanczosFactor);
        weights += coeff;

        vec2 srcTexCoord = vec2(colFp/float(srcWidth), texCoord.y);
        vec4 texel = texture2D(image, srcTexCoord);
        contrib += coeff * texel.rgb;
    }

    contrib /= weights;
    contrib = clamp(contrib, 0.0, 1.0);

    return vec4(contrib, 1.0);
}

void main() {
    gl_FragColor = LanczosX(image, transformedTexCoord);
}
