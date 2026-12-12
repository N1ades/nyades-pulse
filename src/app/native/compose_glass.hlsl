// Presentation only: rust-glass 0.4.0 produces the actual glass and controls.
// t0 is a straight RGBA8 upload through B8G8R8A8_UNORM, t1 is Pulse BGRA ink.
// No refraction, blur, lighting, extra textures or desktop sampling here.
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
    float2 p=pos.xy/frame.z;
    // The host material belongs to Windows. Keep the document independent
    // of the background opacity slider; fully opaque in both dense editors.
    float doc=smoothstep(227.,271.,p.x)*smoothstep(43.,72.,p.y);
    float surface=options.y>1.5 ? 1. : .87+.12*state.x;
    float weight=lerp(.49+.38*state.x,surface,doc);
    // The interior of the sidebar carries labels. Keep the edges free to
    // transmit the Windows backdrop independently of text contrast.
    float2 margin=min(p-float2(14.,14.),float2(234.,686.)-p);
    float inner=smoothstep(3.,21.,min(margin.x,margin.y));
    weight=max(weight,inner*(frame.w>.5?.886:.744));
    if(p.x>248.&&p.y<72.) weight=max(weight,.77+.15*state.x);
    if(state.x>=.999)weight=1.;
    return float4(lerp(color*weight,glyph.rgb,glyph.a),weight*(1.-glyph.a)+glyph.a);
}
