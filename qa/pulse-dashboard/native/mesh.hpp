#pragma once
#include "graphics.hpp"
#include "arm.hpp"
#include <numbers>
namespace ny {
inline Ink tone(Ink base,float gain){
    const auto x=[&](unsigned shift){return u32(std::clamp(float((base>>shift)&255)*gain,0.f,255.f));};
    return (base&0xff000000)|(x(16)<<16)|(x(8)<<8)|x(0);
}
struct MeshPaint{
    struct Face{float depth;Ink ink;std::array<Gdiplus::PointF,4> panel;};
    const ArmCamera& cam;
    std::vector<Face> faces;
    explicit MeshPaint(const ArmCamera& c):cam(c){faces.reserve(600);}
    void add(Vec a,Vec b,Vec c,Vec d,Ink paint){
        const auto n=unit(cross(b-a,d-a),unit(cross(c-a,d-a),cam.depth));
        auto toCam=unit(cam.center-cam.depth*2.5f-(a+b+c+d)*.25f,cam.depth*-1.f);
        if(dot(n,toCam)<0)return;
        auto light=unit(cam.up*.7f-cam.depth*.52f-cam.right*.48f);
        const auto intensity=.68f+std::max(0.f,dot(n,light))*.36f;
        Face f{};
        f.ink=tone(paint,intensity);
        Vec v[4]{a,b,c,d};
        for(int i=0;i<4;i++){auto r=cam.project(v[i]);f.depth+=r.depth;f.panel[i]=Gdiplus::PointF(r.screen.x,r.screen.y);}
        faces.push_back(f);
    }
    void bone(Vec a,Vec b,float widthA,float widthB,Ink paint){
        if(distance(a,b)<.006f)return;
        auto axis=unit(b-a),u=unit(cross(axis,std::abs(axis.y)>.85f?Vec{1,0,0}:Vec{0,1,0}));
        auto v=cross(axis,u);
        constexpr int edges=10;
        auto wrap=[&](int i){
            float phi=float(i)*2.f*std::numbers::pi_v<float>/edges;
            return u*std::cos(phi)+v*std::sin(phi);
        };
        for(int i=0;i<edges;i++){
            const auto p=wrap(i),q=wrap(i+1);
            add(a+p*widthA,a+q*widthA,b+q*widthB,b+p*widthB,paint);
        }
    }
    void sphere(Vec center,Vec radius,Ink paint,Vec right={1,0,0},Vec back={0,0,1}){
        constexpr int edges=12,rings=7;
        auto p=[&](int step,int i){
            float ph=float(i)*2.f*std::numbers::pi_v<float>/edges;
            float lat=(float(step)/rings-.5f)*std::numbers::pi_v<float>;
            float r=std::cos(lat);
            return center+right*(radius.x*r*std::cos(ph))+Vec{0,radius.y*std::sin(lat),0}+back*(radius.z*r*std::sin(ph));
        };
        for(int j=0;j<rings;j++)for(int i=0;i<edges;i++){
            add(p(j,i),p(j+1,i),p(j+1,i+1),p(j,i+1),paint);
        }
    }
    void body(Vec neck,Vec right,Vec back){
        struct RingDims {float y,x,z;};
        constexpr std::array<RingDims,6> rings{{
            {-.385f,.072f,.055f},{-.345f,.115f,.080f},{-.22f,.122f,.090f},
            {-.13f,.164f,.088f},{-.061f,.187f,.078f},{0.f,.099f,.066f}}};
        constexpr int edges=12;
        auto p=[&](const RingDims& r,int i){
            auto a=float(i)*2.f*std::numbers::pi_v<float>/edges;
            return neck+right*(r.x*std::cos(a))+back*(r.z*std::sin(a))+Vec{0,r.y,0};
        };
        for(size_t j=1;j<rings.size();j++)for(int i=0;i<edges;i++){
            auto a=p(rings[j-1],i),b=p(rings[j],i),c=p(rings[j],i+1),d=p(rings[j-1],i+1);
            add(a,b,c,d,(j==4?0xff3d5267:0xff33485e));
        }
    }
    void output(PenPlot& p){
        std::stable_sort(faces.begin(),faces.end(),[](auto& a,auto& b){return a.depth>b.depth;});
        auto mode=p.g.GetSmoothingMode();p.g.SetSmoothingMode(Gdiplus::SmoothingModeNone);
        for(const auto& f:faces){
            Gdiplus::SolidBrush b{Gdiplus::Color(f.ink)};p.g.FillPolygon(&b,f.panel.data(),4);
        }
        p.g.SetSmoothingMode(mode);
    }
};
inline Ink armColor(ChoiceKind c){
    return c==WaistArm?rose:c==BranchA||c==BaseArm?gold:c==NoArm?soft:purple;
}
inline void ground(PenPlot& p,const ArmCamera& c,Vec head,Vec right,Vec back){
    const auto center=head+Vec{0,-.630f,0};
    for(int i=-5;i<=5;i++){
        float k=float(i)*.079f;
        auto a=right*k,b=back*k;
        const auto x=right*.40f,z=back*.40f;
        auto color=i==0?0xff2e4657:0xff1d303e;
        p.line(c(center+a-z),c(center+a+z),color,1.35f);
        p.line(c(center+b-x),c(center+b+x),color,1.35f);
    }
}
inline void ring(PenPlot& p,const ArmCamera& c,const ArmPose& arm){
    if(distance(arm.hand,arm.shoulder)<.001f)return;
    const auto axis=unit(arm.hand-arm.shoulder);
    const auto center=arm.shoulder+axis*dot(arm.elbow-arm.shoulder,axis);
    auto a=arm.elbow-center,b=cross(axis,a);
    Pt prev=c(center+a);
    for(int i=1;i<=88;i++){
        auto rad=float(i)*(2.f*std::numbers::pi_v<float>/88.f);
        auto next=c(center+a*std::cos(rad)+b*std::sin(rad));
        p.line(prev,next,0x88ffc268,2.1f,true);prev=next;
    }
}
inline void mannequin(PenPlot& p,const Snapshot& s,const Ui& ui,const ArmCamera& c,const ArmPose& arm){
    const auto sign=s.side?1.f:-1.f;
    float heading=ui.demo?0.f:ui.heading;
    const Vec r{std::cos(heading),0,std::sin(heading)},b{-r.z,0,r.x};
    const Vec neck=s.head+Vec{0,-.131f,0};
    ground(p,c,s.head,r,b);
    // Ghost only: position of the torso and rest anatomy is not measured.
    MeshPaint paint(c);
    paint.body(neck,r,b);
    paint.bone(s.head+Vec{0,-.082f,0},neck+Vec{0,-.032f,0},.047f,.060f,0xff3a5168);
    paint.sphere(s.head,{.084f,.103f,.082f},0xff405b70,r,b);
    auto other=neck+Vec{0,-.070f,0}-r*(.161f*sign);
    auto otherElbow=other+Vec{0,-.225f,0}-r*(.055f*sign)+b*.024f;
    auto otherHand=otherElbow+Vec{0,-.120f,0}+r*(.110f*sign)-b*.076f;
    paint.bone(other,otherElbow,.040f,.026f,0xff34495d);
    paint.bone(otherElbow,otherHand,.028f,.018f,0xff2e4152);
    paint.sphere(other,{.044f,.044f,.044f},0xff364c60);
    paint.sphere(otherElbow,{.029f,.029f,.029f},0xff374c60);
    // HMD observation location. Cyan hardware is never painted onto an inferred joint.
    paint.sphere(s.head-b*.068f+Vec{0,.023f,0},{.068f,.026f,.023f},0xff6694a6,r,b);
    if(arm.type!=NoArm){
        const auto color=armColor(arm.type);
        const auto shoulder=arm.shoulder,elbow=arm.elbow,hand=arm.hand;
        const auto cuff=neck+Vec{0,-.070f,0}+r*(sign*.115f);
        paint.bone(cuff,shoulder,.045f,.035f,0xff4b6074);
        paint.bone(shoulder,elbow,.027f,.017f,color);
        paint.bone(elbow,hand,.019f,.013f,color);
        paint.sphere(shoulder,{.034f,.034f,.034f},0xffadbbc8);
        paint.sphere(elbow,{.037f,.037f,.037f},color);
        if(ui.locus)ring(p,c,arm);
        if(ui.trace && ui.demo && !ui.clip && (arm.type==BranchA || arm.type==BranchB)){
            auto last=arm.elbow;
            const auto t=ui.at;
            for(u32 step=1;step<=18 && t>=step*53;step++){
                auto f=armToy(fixture(ui.side,t-step*53));const auto& e=f.views[2];
                if(e.state!=Many)break;
                auto next=e.choices[arm.type==BranchA?0:1];
                p.line(c(last),c(next),(color&0xffffff)|(static_cast<Ink>(132-step*5)<<24),3.7f);
                last=next;
            }
        }else if(ui.trace && (arm.type==BaseArm && ui.mode==3 || ui.mode!=3) && !(ui.demo && !ui.clip)){
            auto n=ui.trail.size();
            if(n>=2)for(size_t i=1;i<n;i++)
                p.line(c(s.head+ui.trail[i-1].second),c(s.head+ui.trail[i].second),
                    (color&0xffffff)|static_cast<Ink>(142*i/n)<<24,3.8f);
        }
    }
    if(s.observed&Hand)paint.sphere(s.hand,{.035f,.040f,.035f},cyan);
    paint.output(p);
    if((s.observed&Waist) && (ui.mode==1 || ui.mode==3))
        p.marker(c(s.waist),7,0xff5898a7,Disk);
}
}
