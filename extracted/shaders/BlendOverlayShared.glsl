// Unlike iOS, we use helper methods instead of #define macros. This is because the functional programming
// aspects used in iOS were failing on certain android devices (Galaxy S3)
float blendOverlay(float base, float blend)
{
    return (base < 0.5 ? (2.0 * base * blend) : (1.0 - 2.0 * (1.0 - base) * (1.0 - blend)));
}

vec3 blend(vec3 base, vec3 blend)
{
    return vec3(blendOverlay(base.r, blend.r), blendOverlay(base.g, blend.g), blendOverlay(base.b, blend.b));
}
