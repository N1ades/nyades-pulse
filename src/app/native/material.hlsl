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
// Wide linear scatter only in the leading extension of a real plot.
// The outer 16 DIP remain unfiltered to preserve geometric refraction.
float3 scatter(float2 p){
    // Consecutive bilinear footprints cover the whole kernel. No nine-point
    // ghost strokes at fractional DPI. Restricted to the sidebar image extent.
    float2 pix=p*frame.z;
    float3 result=0;
    float total=0;
    [loop] for(int y=-7; y<=7; ++y) {
        [loop] for(int x=-7; x<=7; ++x) {
            float2 v=float2(x,y);
            float k=exp2(-dot(v,v)*.050);
            result+=k*decode(content.SampleLevel(linearClamp,(pix+v*1.86)/frame.xy,0.).rgb);
            total+=k;
        }
    }
    return result/max(total,.001);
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
    float item=-sd(itemQ,float2(99.,16.5),10.);
    float chosen=aa(item);
    float opacity=state.x, focus=lerp(.42,1.,state.y);
    float3 color=base;
    float3 dye=lerp(float3(.985,.989,1.),float3(.091,.10,.118),dark);
    float3 active=lerp(dye,accent.rgb,lerp(.174,.236,dark));
    float2 toolsQ=p-float2(1008.,35.);
    float tl=-sd(toolsQ,float2(100.,19.),19.);
    float tools=aa(tl);
    // In the exposed perimeter the Windows material remains visible. The
    // working surface and field text have their own predictable density.
    float paper=smoothstep(220.,273.,p.x);
    float a=lerp(.19+.36*opacity,.78+.23*opacity,paper);
    if(options.y>=1.5) {
        // Dense forms intentionally sit on a stable, opaque reading surface.
        a=lerp(a,1.,smoothstep(228.,271.,p.x)*smoothstep(45.,72.,p.y));
    }
    if(opacity>=.999){
        color=lerp(base,lerp(dye,active,chosen),panel);
        color=lerp(color,lerp(.91.xxx,.18.xxx,dark),tools);
        a=1.;
    }else{
        float2 toward=float2(options.x,proof.w)-p;
        float cursor=state.w*exp(-dot(toward,toward)/8300.);
        float2 axis=normalize(float2(-.49,-.87)+cursor*toward*.005);
        if(d>-.8/frame.z) {
            float key=dot(-g,axis);
            float slope=saturate(d/16.);
            float edge=4.*slope*(1.-slope);
            float farSide=max(-key,0.);
            float bounce=.22+.78*bell((p.y-597.)/86.);
            float studio=saturate(.035+max(0.,key)*(.3+.70*bell((p.x-62.)/81.))+farSide*bounce+cursor*.86);
            float glint=bell((d-.72)/.57);
            float rim=bell((d-1.6)/.78);
            // Grazing light is concentrated at the top-leading and opposite
            // trailing shoulder; illumination moves with the pointer.
            float3 env=lerp(float3(.41,.47,.59),float3(.017,.021,.029),dark);
            env+=focus*((8.+3.7*cursor)*studio*glint+.31*rim*studio+.12*edge*cursor);
            env+=.033*decode(accent.rgb)*edge;
            float2 gn=-outward(itemQ,float2(99.,16.5),10.);
            bool overItem=item>0. && d>=16.;
            float depth=overItem?item:d;
            float2 grad=overItem?gn*smoothstep(16.,28.,d):g;
            float3 light=transmitRGB(p,depth,grad,overItem?8.:16.,env,base);
            if(options.y==1. && d>12. && p.y>166. && p.y<487.) {
                // Use the same sample whenever the selected row is the optic.
                float3 soft=scatter(p);
                light=lerp(light,soft, .975*smoothstep(12.,29.,d));
            }
            float3 glass=encode(light);
            float inside=smoothstep(7.,23.,d);
            glass=lerp(glass,dye,lerp(.54,.65,dark)*inside);
            glass=lerp(glass,active,chosen*.87);
            glass*=1.-.08*farSide*bell((d-1.58)/.53);
            glass+=.04*rim*max(key,0.);
            color=lerp(color,glass,panel);
            float density=lerp(.633,.752,dark)+.104*opacity;
            float coverage=density-.12*bell((d-1.89)/1.58);
            float chroma=max(glass.r,max(glass.g,glass.b))-min(glass.r,min(glass.g,glass.b));
            // An authentic colored detail touching a shoulder needs to stay
            // visible at exactly the point of greatest angular deflection.
            coverage=lerp(coverage,.96,edge*smoothstep(.04,.31,chroma));
            coverage=lerp(coverage,.96,glint*studio);
            coverage=lerp(coverage,max(coverage,.925),chosen*.91);
            a=lerp(a,coverage,panel);
        }
        // Real cast shadow in premultiplied space, not a duplicate border.
        float shadow=sd(panelQ-float2(1.7,3.8),float2(110.,336.),32.);
        float shade=(1.-panel)*(.102*exp(-abs(shadow)*.33)+.102*exp(-abs(shadow)*.078));
        if(tl>-24.){
            float2 gtool=-outward(toolsQ,float2(100.,19.),19.);
            float k=dot(-gtool,axis);
            float lamp=max(k,0.)+.43*max(-k,0.);
            float3 e=lerp(.68.xxx,.055.xxx,dark)+focus*lamp*(5.*bell((tl-.65)/.57)+.45*bell((tl-3.)/2.));
            float3 tool=encode(transmitRGB(p,tl,gtool,14.,e,base));
            tool=lerp(tool,dye,.18);
            tool*=1.-.036*bell((tl-1.38)/.58);
            color=lerp(color,tool,tools);
            float at=lerp(.54,.68+.13*opacity,smoothstep(0.,3.2,tl));
            a=lerp(a,at,tools);
            shade+=(1.-tools)*(.085*exp(-abs(tl)*.64)+.072*exp(-abs(tl)*.14));
        }
        if(loupe.z>0.){
            float2 v=p-loupe.xy;
            float l=length(v);
            float depth=loupe.z-l;
            float mask=aa(depth);
            if(depth>-.8/frame.z){
                float2 inward=-v/max(l,.001);
                float key=dot(-inward,float2(-.56,-.828));
                float3 environment=.05+focus*(.17+.83*key*key)*(5.7*bell((depth-.81)/.7)+.77*bell((depth-5.)/2.5));
                float3 glass=encode(transmitRGB(p,depth,inward,min(16.,.8*loupe.z),environment,base));
                color=lerp(color,glass,mask);
                a=lerp(a,.973,mask);
            }
            shade+=.21*exp(-abs(length(v-float2(.3,2.1))-loupe.z)*.32)*(1.-mask);
        }
        float shadowAlpha=a+shade*(1.-a);
        color*=a*(1.-shade)/max(shadowAlpha,1.e-5);
        a=shadowAlpha;
    }
    return float4(saturate(color)*a*(1.-letters.a)+letters.rgb*letters.a,a*(1.-letters.a)+letters.a);
}
