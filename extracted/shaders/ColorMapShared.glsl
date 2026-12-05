vec3 ig_texture3D(vec3 texel) {
    float size = 33.0;

    float sliceSize = 1.0 / size;
    float slicePixelSize = sliceSize / size;
    float sliceInnerSize = slicePixelSize * (size - 1.0);
    float xOffset = 0.5 * sliceSize + texel.x * (1.0 - sliceSize);
    float yOffset = 0.5 * slicePixelSize + texel.y * sliceInnerSize;
    float zOffset = texel.z * (size - 1.0);
    float zSlice0 = floor(zOffset);
    float zSlice1 = zSlice0 + 1.0;
    float s0 = yOffset + (zSlice0 * sliceSize);
    float s1 = yOffset + (zSlice1 * sliceSize);
    vec4 slice0Color = texture2D(map, vec2(xOffset, s0));
    vec4 slice1Color = texture2D(map, vec2(xOffset, s1));
    return mix(slice0Color, slice1Color, zOffset - zSlice0).rgb;
}
