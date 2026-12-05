
precision highp float;
precision highp int;

varying vec2 transformedTexCoord;

uniform sampler2D image;

uniform int srcHeight;
uniform float scale; // scale = srcHeight / dstHeight;
uniform float lanczosFactor;
uniform float srcLanczosFactor; // srcLanczosFactor = lanczosFactor * scale;

const int MAX_HALF_ITERATIONS = 20;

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

vec4 LanczosY(sampler2D image, vec2 texCoord) {

    float srcRowFp = texCoord.y * float(srcHeight);

    float srcBottomLimitFp = srcRowFp - srcLanczosFactor;
    float srcBottomRowFp = ceil(srcBottomLimitFp - 0.5) + 0.5;

    float srcTopLimitFp = srcRowFp + srcLanczosFactor;
    float srcTopRowFp = floor(srcTopLimitFp - 0.5) + 0.5;

    //  int bottom = max(int(srcBottomRowFp), 0);
		int bottom = int(srcBottomRowFp);
		bottom = (bottom >= 0) ? bottom : 0;

    //	int top = min(int(srcTopRowFp), srcHeight - 1);
		int top = int(srcTopRowFp);
		int maxTop = srcHeight - 1;
		top = (top <= maxTop) ? top : maxTop;

    vec3 contrib = vec3(0.0, 0.0, 0.0);
		float weights = 0.0;

    int row = bottom;
    for (int count = 0; count < MAX_HALF_ITERATIONS; count++)
    {
        float rowFp = float(row) + 0.5;
        float distance = abs(srcRowFp - rowFp);
        distance /= scale;

        float coeff = lanczosFunc(distance, lanczosFactor);
        weights += coeff;

        vec2 srcTexCoord = vec2(texCoord.x, rowFp/float(srcHeight));
        vec4 texel = texture2D(image, srcTexCoord);
        contrib += coeff * texel.rgb;

        row += 2;
        if (row > top) {
            break;
        }
    }
    row = bottom + 1;
    for (int count = 0; count < MAX_HALF_ITERATIONS; count++)
    {
        float rowFp = float(row) + 0.5;
        float distance = abs(srcRowFp - rowFp);
        distance /= scale;

        float coeff = lanczosFunc(distance, lanczosFactor);
        weights += coeff;

        vec2 srcTexCoord = vec2(texCoord.x, rowFp/float(srcHeight));
        vec4 texel = texture2D(image, srcTexCoord);
        contrib += coeff * texel.rgb;

        row += 2;
        if (row > top) {
            break;
        }
    }

    contrib /= weights;
    contrib = clamp(contrib, 0.0, 1.0);

    return vec4(contrib, 1.0);
}

void main() {
    gl_FragColor = LanczosY(image, transformedTexCoord);
}
