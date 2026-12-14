#pragma once
#include "model.hpp"
#include <numbers>
namespace ny {
enum ChoiceKind {NoArm, BaseArm, WaistArm, BoundArm, BranchA, BranchB};
struct ArmPose { ChoiceKind type=NoArm;Vec shoulder{},elbow{},hand{}; };
struct ArmPair { ArmPose slot[2];u32 count=0;bool many=false; };
inline ArmPair chooseArms(const Snapshot* s,u32 mode){
    ArmPair result;
    if(!s || mode>3)return result;
    auto& h=s->views[2];
    auto put=[&](u32 i){
        const auto& e=s->views[i];
        if(hasPoint(e.state))result.slot[result.count++]={i==0?BaseArm:i==1?WaistArm:BoundArm,e.shoulder,e.point,s->hand};
    };
    if(mode>=2 && h.state==Many && h.n>=2 && h.n<=8 && h.n%2==0){
        const auto j=h.n==2?0u:(h.n/4)*2;
        result.count=2;result.many=true;
        result.slot[0]={BranchA,h.shoulder,h.choices[j],s->hand};
        result.slot[1]={BranchB,h.shoulder,h.choices[j+1],s->hand};
    }else if(mode==3){
        put(0);
        if(h.state==Bound)put(2);
        else put(1);
    }else{
        put(mode);
    }
    return result;
}
inline Vec unit(Vec v,Vec fallback={0,1,0}){
    float n=dot(v,v);return n>1.e-14f?v*(1.f/std::sqrt(n)):fallback;
}
inline Snapshot armToy(const Snapshot& f){
    Snapshot t=f;
    const auto sign=f.side?1.f:-1.f;
    // Rigidly rotate each teaching snapshot to a natural reaching pose.
    // These are synthetic inputs: marks are not data from a device.
    const auto old0=unit(f.hand),old1=Vec{sign*old0.y,-sign*old0.x,0},old2=Vec{0,0,1};
    const auto turn=std::sin((float(f.source_ms)-5500.f)*.0011f)*.29f;
    const auto now0=unit({sign*(.20f+turn),-.31f,-.925f});
    const auto side=Vec{sign,0,0};
    const auto out=unit(side-now0*dot(side,now0));
    const auto down=cross(out,now0)*-sign;
    const auto now1=(out+down)*.70710678f,now2=(out-down)*.70710678f;
    const auto shift=Vec{sign*.188f,0,0};
    auto map=[&](Vec v){return shift+now0*dot(v,old0)+now1*dot(v,old1)+now2*dot(v,old2);};
    t.head={0,.249f,.013f};t.waist={0,-.307f,.044f};t.hand=map(f.hand);
    for(auto& e:t.views){
        if(!hasModel(e.state))continue;
        e.shoulder=map(e.shoulder);if(hasPoint(e.state))e.point=map(e.point);
        for(u32 j=0;j<e.n;j++)e.choices[j]=map(e.choices[j]);
    }
    return t;
}
struct Pw{Pt screen;float depth,scale;};
struct ArmCamera {
    Vec center,right,up,depth;
    Pt origin;
    float zoom;
    Pw project(Vec p)const{
        auto q=p-center;
        float z=dot(depth,q),k=zoom*(2.5f/std::clamp(2.5f+z,.6f,6.f));
        return {{origin.x+dot(right,q)*k,origin.y-dot(up,q)*k},z,k};
    }
    Pt operator()(Vec v)const{return project(v).screen;}
};
inline ArmCamera armCamera(const Snapshot& s,const Ui& ui,Pt center,float maxScale){
    float sign=s.side?1.f:-1.f;
    float ang=(ui.oblique?-sign*.59f:0.f)+float(ui.orbit)*std::numbers::pi_v<float>/12.f;
    if(!ui.demo)ang+=ui.heading;
    float pitch=ui.top?1.57079633f:ui.oblique?.125f:0.f;
    const Vec r{std::cos(ang),0,std::sin(ang)};
    const Vec look{-r.z,0,r.x};
    const Vec yawR{std::cos(ui.demo?0.f:ui.heading),0,std::sin(ui.demo?0.f:ui.heading)};
    auto anchor=s.head+Vec{0,-.320f,0}+yawR*(sign*.035f);
    ArmCamera cam{anchor,r,Vec{0,std::cos(pitch),0}+look*std::sin(pitch),
        look*std::cos(pitch)-Vec{0,std::sin(pitch),0},center,maxScale};
    // Fit joint volumes, not just centrelines, inside each actual 472 x 392 crop.
    // Use the near edge in perspective and identical scale for both cards.
    auto include=[&](Vec pos,float radius){
        auto v=pos-anchor;
        const float k=2.5f/std::clamp(2.5f+dot(v,cam.depth)-radius,.6f,6.f);
        cam.zoom=std::min(cam.zoom,224.f/((std::abs(dot(v,cam.right))+radius)*k));
        cam.zoom=std::min(cam.zoom,184.f/((std::abs(dot(v,cam.up))+radius)*k));
    };
    include(s.head,.11f); include(s.hand,.045f);
    include(s.head-Vec{0,.49f,0},.145f);
    if(s.observed&Waist)include(s.waist,.022f);
    for(const auto& e:s.views)if(hasModel(e.state)){
        include(e.shoulder,.045f); if(hasPoint(e.state))include(e.point,.045f);
        for(u32 j=0;j<e.n;j++)include(e.choices[j],.045f);
    }
    return cam;
}
inline Ui teachingUi(){
    Ui ui;
    ui.demo=true;ui.paused=true;ui.side=1;ui.mode=3;ui.at=4500;
    ui.tick(0);
    return ui;
}
}
