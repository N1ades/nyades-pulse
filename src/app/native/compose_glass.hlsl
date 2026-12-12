// Presentation only: rust-glass 0.4.0 produces the actual glass and controls.
// t0 is a straight RGBA8 upload through B8G8R8A8_UNORM, t1 is Pulse BGRA ink.
// t2 contains only user-controlled fills. No capture, arbitrary desktop
// lookup, or global HWND dimming. Return premultiplied DXGI alpha.
Texture2D<float4> fills:register(t2);
Texture2D<float4> scene:register(t0);
Texture2D<float4> ink:register(t1);
cbuffer Frame:register(b0){
    float4 frame;
    float4 state;
    float4 accent;
    float4 loupe;
    float4 proof;
    float4 options;
};
float4 vert(uint id:SV_VertexID):SV_Position {
    float2 uv=float2((id<<1)&2,id&2);
    return float4(uv*float2(2,-2)+float2(-1,1),0,1);
}
float4 frag(float4 pos:SV_Position):SV_Target {
    int3 texel=int3(int2(pos.xy),0);
    float4 glyph=ink.Load(texel);
    float3 color=scene.Load(texel).bgr;
    float4 fill=fills.Load(texel);
    float3 base=lerp(color,fill.rgb,fill.a);
    float opacity=saturate(state.x);
    float4 below=float4(base*opacity,opacity);
    // Outline glyphs, not their layout bounds: at zero there is no material
    // left in the blank areas of a window, control, popup, or document.
    if(opacity<.98&&glyph.a<.999){
        float4 edge=0.;
        [unroll]for(int y=-1;y<=1;++y){
            [unroll]for(int x=-1;x<=1;++x){
                float4 neighbour=ink.Load(texel+int3(x,y,0));
                if(neighbour.a>edge.a)edge=neighbour;
            }
        }
        // Approximate linear luminance to pick the higher-contrast polarity,
        // including bright reds which have low straight sRGB luma.
        float luma=dot(edge.rgb*edge.rgb,float3(.2126,.7152,.0722));
        float inverse=luma>.205?0.:1.;
        float halo=.95*edge.a*(1.-smoothstep(.20,.98,opacity));
        below=lerp(below,float4(inverse.xxx,1.),halo);
    }
    return lerp(below,float4(glyph.rgb,1.),glyph.a);
}
