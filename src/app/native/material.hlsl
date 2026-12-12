// Straight-alpha sRGB app rasters only. No desktop texture or capture.
// HostBackdropBrush belongs to DWM; it is not sampled here.
Texture2D<float4> content:register(t0);
Texture2D<float4> ink:register(t1);
SamplerState linearClamp:register(s0);
cbuffer Frame:register(b0){
    float4 frame; // width, height, dpi, dark
    float4 state; // opacity, focus, selected center y, hover/press
    float4 accent;
    float4 loupe; // sample anchor & radius in DIP, pinned
    float4 proof; // UV scale, UV diagnostic 1..3, optical control, pointer y
    float4 options; // pointer x, reserved, test IOR, reserved
};
float4 vert(uint id:SV_VertexID):SV_Position{
    float2 uv=float2((id<<1)&2,id&2);
    return float4(uv*float2(2,-2)+float2(-1,1),0,1);
}
float sd(float2 p,float2 bounds,float radius){
    float2 q=abs(p)-bounds+radius;
    return min(max(q.x,q.y),0)+length(max(q,0))-radius;
}
float2 outward(float2 p,float2 bounds,float radius){
    float2 q=abs(p)-bounds+radius;
    float2 normal=max(q,0);
    if(dot(normal,normal)<0.0001) normal=q.x>q.y ? float2(1,0) : float2(0,1);
    return sign(p)*normalize(normal);
}

float3 decode(float3 c) {
    return lerp(c/12.92,pow(max((c+.055)/1.055,0.),2.4),step(.04045,c));
}
float3 encode(float3 l) {
    l=saturate(l);
    return lerp(l*12.92,1.055*pow(l,1./2.4)-.055,step(.0031308,l));
}
// The app background is opaque. Interpolate *after* decoding sRGB.
// The control plane contains alpha; its glyphs are never filtered by a lens.
float3 radiance(float2 p){
    int2 maxxy=int2(frame.xy)-1;
    float2 s=clamp(p*frame.z-.5,0.,float2(maxxy));
    int2 i=int2(s), j=min(i+1,maxxy);
    float2 f=frac(s);
    float3 c00=decode(content.Load(int3(i,0)).rgb);
    float3 c10=decode(content.Load(int3(j.x,i.y,0)).rgb);
    float3 c01=decode(content.Load(int3(i.x,j.y,0)).rgb);
    float3 c11=decode(content.Load(int3(j,0)).rgb);
    return lerp(lerp(c00,c10,f.x),lerp(c01,c11,f.x),f.y);
}
// Lossless dielectric for incoherent, unpolarized light (single transit).
float reflectance(float n1,float n2,float ci,float ct) {
    float2 a=float2(n1,n2)*ci,b=float2(n2,n1)*ct;
    float2 r=(a-b)/max(a+b,1.e-6);
    return saturate(.5*dot(r,r));
}
struct Trace { float2 shift; float fresnel; };
Trace transmit(float depth,float2 inward,float w,float index) {
    float t=saturate(depth/w);
    float height=w*(.20+.44*t*t*(3.-2.*t));
    float3 N=normalize(float3(-2.64*t*(1.-t)*inward,1.));
    float3 T=refract(float3(0,0,-1),N,1./index);
    float3 E=refract(T,float3(0,0,1),index);
    Trace ray;
    // At total internal reflection HLSL returns the zero vector.
    if(T.z>=-1.e-6 || E.z>=-1.e-6) { ray.shift=0.;ray.fresnel=1.;return ray; }
    float f1=reflectance(1.,index,N.z,saturate(-dot(T,N)));
    float f2=reflectance(index,1.,saturate(-T.z),saturate(-E.z));
    ray.shift=height*T.xy/(-T.z)+(.20*w)*E.xy/(-E.z);
    ray.fresnel=1.-(1.-f1)*(1.-f2);
    return ray;
}
float aa(float d){return saturate(.5+d*frame.z);}
float bell(float u){return exp(-u*u);}
float3 transmitRGB(float2 p,float depth,float2 inward,float w,float3 environment,float3 base){
    float3 index=options.z>0.?options.zzz:float3(1.49,1.50,1.51);
    Trace r=transmit(depth,inward,w,index.x);
    Trace g=transmit(depth,inward,w,index.y);
    Trace b=transmit(depth,inward,w,index.z);
    float3 lit=decode(base);
    if(depth<w && proof.x>0.){
        lit.r=radiance(p+r.shift*proof.x).r;
        lit.g=radiance(p+g.shift*proof.x).g;
        lit.b=radiance(p+b.shift*proof.x).b;
    }
    return lerp(lit,environment,float3(r.fresnel,g.fresnel,b.fresnel));
}
float4 frag(float4 pos:SV_Position):SV_Target{
    float2 p=pos.xy/frame.z;
    float4 letters=ink.Load(int3(int2(pos.xy),0));
    float3 base=content.Load(int3(int2(pos.xy),0)).rgb;
    float dark=frame.w;
    float2 panelQ=p-float2(124.,350.);
    float d=-sd(panelQ,float2(110.,336.),32.);
    float2 g=-outward(panelQ,float2(110.,336.),32.);
    if(proof.y>.5){
        float index=options.z>0.?options.z:1.48+.01*proof.y;
        Trace m=transmit(d,g,16.,index);
        return float4(.5+m.shift/16.,d>=0.?m.fresnel:0.,1.);
    }
    // A matched-radiance diagnostic isolates the exact optical path.
    if(proof.z>.5) {
        float3 lit=transmitRGB(p,d,g,16.,decode(.5.xxx),base);
        return float4(encode(lit),1.);
    }
    float panel=aa(d);
    float2 itemQ=p-float2(124.,state.z);
    float item=-sd(itemQ,float2(99.,20.),20.);
    float chosen=aa(item);
    float opacity=state.x, focus=lerp(.43,1.,state.y);
    float3 color=base;
    float3 dye=lerp(float3(.972,.974,.989),float3(.091,.096,.112),dark);
    float3 active=lerp(dye,accent.rgb,lerp(.127,.22,dark));
    float a=lerp(opacity,max(opacity,.698+.23*opacity),smoothstep(223.,269.,p.x));
    if(opacity>=.999){
        color=lerp(base,lerp(dye,active,chosen),panel);
        a=1.;
    }else{
        if(d>-.8/frame.z) {
            float edge=bell((d-5.8)/5.2);
            float silhouette=bell((d-1.)/.80);
            float2 toward=float2(options.x,proof.w)-p;
            float cursor=state.w*exp(-dot(toward,toward)/6700.);
            float2 axis=normalize(float2(-.53,-.85)+cursor*toward*.005);
            float key=dot(-g,axis);
            float shine=.27+.73*key*key;
            // Environment radiance can exceed display white before Fresnel.
            float3 env=lerp(float3(.18,.19,.23),float3(.023,.026,.034),dark);
            env+=focus*shine*(.38*edge+5.25*silhouette)*(1.+cursor);
            env+=.12*decode(accent.rgb)*edge;
            // A single changing shape, not glass layered on glass.
            float2 gn=-outward(itemQ,float2(99.,20.),20.);
            // Never mix unequal surface heights across a one-pixel AA mask:
            // that creates foldover. Both profiles have zero slope at the join.
            bool overItem=item>0. && d>=16.;
            float depth=overItem?item:d;
            float2 grad=overItem?gn*smoothstep(16.,28.,d):g;
            float rim=bell((item-.65)/.71);
            env+=focus*rim*(.24+2.55*abs(dot(gn,axis)));
            float3 glass=encode(transmitRGB(p,depth,grad,16.,env,base));
            float trend=smoothstep(247.,265.,p.y)*(1.-smoothstep(315.,331.,p.y));
            // Quiet interior for labels, a light window over the real trend.
            float weight=(1.-edge)*(.28-.23*trend);
            glass=lerp(glass,dye,weight);
            glass=lerp(glass,active,chosen*.58);
            glass*=1.-.065*bell((d-3.1)/1.2)*max(0.,-key);
            color=lerp(color,glass,panel);
            float coverage=clamp(.693+.19*opacity-.39*edge-.24*trend+chosen*.063,.20,.975);
            a=lerp(a,coverage,panel);
        }
        float shadow=sd(panelQ-float2(2.,4.),float2(110.,336.),32.);
        color*=1.-(1.-panel)*(.11*exp(-abs(shadow)*.14)+.055*exp(-abs(shadow)*.038));
        if(loupe.z>0.){
            float2 v=p-loupe.xy;
            float l=length(v);
            float depth=loupe.z-l;
            float mask=aa(depth);
            if(depth>-.8/frame.z){
                float2 inward=-v/max(l,.001);
                float key=dot(-inward,float2(-.56,-.828));
                float3 environment=.06+focus*(.32+.68*key*key)*(6.1*bell((depth-.81)/1.)+1.3*bell((depth-5.)/2.5));
                float3 glass=encode(transmitRGB(p,depth,inward,16.,environment,base));
                color=lerp(color,glass,mask);
                a=lerp(a,.977,mask);
            }
            color*=1.-.20*exp(-abs(length(v-float2(.3,2.1))-loupe.z)*.26)*(1.-mask);
        }
    }
    return float4(saturate(color)*a*(1.-letters.a)+letters.rgb*letters.a,a*(1.-letters.a)+letters.a);
}

