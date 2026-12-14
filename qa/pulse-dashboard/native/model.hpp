#pragma once
#include "contract.hpp"
namespace ny {
inline Vec operator+(Vec a,Vec b){return {a.x+b.x,a.y+b.y,a.z+b.z};}
inline Vec operator-(Vec a,Vec b){return {a.x-b.x,a.y-b.y,a.z-b.z};}
inline Vec operator*(Vec a,float f){return {a.x*f,a.y*f,a.z*f};}
inline float dot(Vec a,Vec b){return a.x*b.x+a.y*b.y+a.z*b.z;}
inline Vec cross(Vec a,Vec b){return {a.y*b.z-a.z*b.y,a.z*b.x-a.x*b.z,a.x*b.y-a.y*b.x};}
inline float distance(Vec a,Vec b){return std::sqrt(dot(a-b,a-b));}
inline bool finite(Vec v){return std::abs(v.x)<=10000 && std::abs(v.y)<=10000 && std::abs(v.z)<=10000;}
inline bool empty(Vec v){return v.x==0 && v.y==0 && v.z==0;}
inline bool hasPoint(u32 state){return state==Bound || state==Inferred;}
inline bool hasModel(u32 state){return hasPoint(state) || state==Many;}
inline Estimate unavailable(State s){Estimate a{};a.state=s;a.oldest_age_ms=Invalid;return a;}
// Inputs are already immutable, copied into process memory. No template pose on loss.
inline std::optional<Snapshot> validated(Snapshot s,u32 side,u64 now){
    if(!s.epoch || side>1 || s.side!=side || now<s.source_ms || now-s.source_ms>80
       || s.observed>15 || (s.observed&3)!=3 || !finite(s.head) || !finite(s.hand) || !finite(s.waist))return {};
    const auto age=now-s.source_ms;
    if(s.optical_age_ms+age>80)return {};
    // V1 carries no independent "hybrid used waist" bit. If a waist
    // participated, conservatively retire all dependent hypotheses with it.
    const bool lostWaist=(s.observed&Waist)!=0 && s.waist_age_ms+age>80;
    if(!(s.observed&Waist) || lostWaist){
        s.observed&=~Waist;
        s.waist={};
    }
    if(s.d3_age_ms+age>200)s.observed&=~Watch;
    for(int i=0;i<3;i++){
        auto& e=s.views[i];
        if(e.state>Inferred || e.n>8 || !(e.spread_m>=0 && e.spread_m<=10) || !finite(e.shoulder) || !finite(e.point))return {};
        if(!hasPoint(e.state) && !empty(e.point))return {};
        if(e.n && e.state!=Bound && e.state!=Many)return {};
        if(e.state==Many && (e.n<2 || e.n%2))return {};
        if((i==0 && (e.state==NeedWaist || e.state==NeedWatch)) ||
           (i<2 && (e.state==Bound || e.state==Many)) || (i==2 && e.state==Inferred))return {};
        for(u32 j=0;j<8;j++){
            if(!finite(e.choices[j]) || (j>=e.n && !empty(e.choices[j])))return {};
        }
        if(!hasModel(e.state)){e=unavailable(static_cast<State>(e.state));continue;}
        if(i==1 && !(s.observed&Waist)){e=unavailable(s.waist_age_ms==Invalid?NeedWaist:Stale);continue;}
        if(i==2 && lostWaist){e=unavailable(Stale);continue;}
        if(i==2 && !(s.observed&Watch)){e=unavailable(s.d3_age_ms==Invalid?NeedWatch:Stale);continue;}
        if(e.oldest_age_ms+age>(i==2?200u:80u)){e=unavailable(Stale);continue;}
        if(distance(e.shoulder,s.head)>2 || distance(e.shoulder,s.hand)>3)return {};
        if(hasPoint(e.state) && distance(e.point,e.shoulder)>2)return {};
        for(u32 j=0;j<e.n;j++)if(distance(e.choices[j],e.shoulder)>2)return {};
    }
    return s;
}
inline bool sameCoverage(const Snapshot& a,const Snapshot& b){
    if(a.observed!=b.observed)return false;
    for(u32 i=0;i<3;i++)if(a.views[i].state!=b.views[i].state)return false;
    return true;
}
inline Rect rect(Control c){
    // Touch surfaces >= 80 px. The chart and controller targets never move.
    switch(c){
    case RecoverBase:case RecoverDemo:return {363,590,392,96};
    case Live:return {844,25,202,84};case Demo:return {1058,25,234,84};case Replay:return {1304,25,254,84};
    case Base:case Torso:case Hybrid:case Compare:return {42+384.f*(int(c)-int(Base)),137,364,84};
    case Left:return {1116,293,215,80};case Right:return {1343,293,215,80};
    case TurnHome:return {1116,419,140,80};case Front:return {1267,419,140,80};case Top:return {1418,419,140,80};
    case TurnLeft:return {1116,513,215,80};case TurnRight:return {1343,513,215,80};
    case Trace:return {1116,627,215,80};case Locus:return {1343,627,215,80};
    case Pause:return {42,856,210,100};case Scrub:return {278,852,1002,108};
    default:return {};
    }
}
inline Control hit(Pt p,bool demo){
    if(!(p.x>=0 && p.y>=0 && p.x<W && p.y<H))return None;
    for(int id=1; id<(demo?Total:Pause);id++){
        auto c=static_cast<Control>(id);
        auto b=rect(c);
        if(p.x>=b.x && p.x<b.x+b.w && p.y>=b.y && p.y<b.y+b.h)return c;
    }
    return None;
}
inline Pt project(Vec p,Vec head,bool top){
    const auto d=p-head;
    return {d.x*620,(top?d.z:-d.y)*620};
}
// Offline teaching motion. This fixture is never an input to a live estimate.
// Start with an optical example, turn up to the exact mirrored pair at 4.5 s,
// then illustrate a separate supplied constrained state, not measured D3 data.
inline Snapshot fixture(u32 side,u32 ms){
    Snapshot s{};
    s.epoch=1;s.side=side;s.source_ms=1000+ms;s.observed=Hmd|Hand|Waist;
    float sign=side?1.f:-1.f;
    float angle=(float(ms)-4500.f)*0.00042f;
    float c=std::cos(angle),v=std::sin(angle);
    auto rot=[&](Vec p){return Vec{sign*(c*p.x-v*p.y),v*p.x+c*p.y,p.z};};
    s.head={-.18f*sign,.23f,-.07f};s.hand=rot({0,.43f,0});s.waist={-.13f*sign,-.275f,.06f};
    Vec a=rot({.160919478f,.248139535f,-.092906904f});
    Vec b=rot({.160919478f,.248139535f,.092906904f});
    auto& base=s.views[0];base.state=Inferred;
    base.point=rot({.096f,.248139535f,.159093595f});
    // Independent illustrative torso solution from a shifted shoulder.
    auto& torso=s.views[1];torso.state=Inferred;torso.shoulder={.047f*sign,-.018f,.035f};
    Vec axis=s.hand-torso.shoulder;
    float d=distance(axis,{});Vec unit=axis*(1.f/d);
    float t=(.31f*.31f-.26f*.26f+d*d)/(2*d);
    auto normal=cross(unit,{0,0,sign});
    normal=normal*(1.f/distance(normal,{}));
    float radius=std::sqrt(std::max(0.f,.31f*.31f-t*t));
    torso.point=torso.shoulder+unit*t+(normal*.72f+cross(unit,normal)*std::sqrt(1-.72f*.72f))*radius;
    auto& hybrid=s.views[2];
    if(ms<3000){
        hybrid=unavailable(NeedWatch);s.d3_age_ms=Invalid;
    }else{
        s.observed|=Watch;
        if(ms<6000){
            hybrid.state=Many;
            hybrid.n=2;hybrid.choices[0]=a;hybrid.choices[1]=b;hybrid.spread_m=distance(a,b);
        }else{
            hybrid.state=Bound;hybrid.point=a;
            hybrid.n=3;
            for(u32 i=0;i<3;i++){
                float beta=(float(i)-1)*.134f;
                hybrid.choices[i]=rot({.18581381f*std::cos(beta-.5235988f),.248139535f,.18581381f*std::sin(beta-.5235988f)});
            }
            hybrid.spread_m=distance(hybrid.choices[0],hybrid.choices[2]);
        }
    }
    return s;
}
// Recovery belongs only to a currently visible empty live card. A change of
// source between press and release cancels rather than firing a hidden action.
inline bool Ui::supportsTrace()const{
    const auto s=drawing();
    if(!s || mode>3)return false;
    const auto& v=s->views;
    if(demo && !clip){
        if(mode==3)return hasModel(v[0].state)||hasModel(v[1].state)||hasModel(v[2].state);
        return hasModel(v[mode].state);
    }
    if(mode==3 && v[2].state==Many)return false;
    return hasPoint(v[mode==3?0:mode].state);
}
inline Control Ui::recovery()const{
    if(demo)return None;
    if(!snap)return RecoverDemo;
    if(mode==0 && wrist)return None;
    const auto& v=snap->views;
    if(mode<3 && hasModel(v[mode].state))return None;
    if(mode==3 && (hasModel(v[0].state)||hasModel(v[1].state)||hasModel(v[2].state)))return None;
    return mode!=0 && hasModel(v[0].state)?RecoverBase:RecoverDemo;
}
inline void Ui::cancel(){hot=pressed=None;owner=cursor=Invalid;}
inline void Ui::drop(){snap.reset();wrist.reset();trail.clear();epoch=0;}
inline std::optional<Snapshot> Ui::drawing()const{
    // Private copy for a drawing, never submitted to Inbox or a tracker.
    auto copy=snap;
    if(copy && wrist && !demo && mode==0){
        copy->hand=wrist->wrist.position;
        auto& e=copy->views[0];e={};e.state=Inferred;
        e.shoulder=wrist->result.shoulder;e.point=wrist->result.elbow;
    }
    return copy;
}
inline void Ui::sample(std::optional<Snapshot> s,u64 now,std::optional<MatchedWrist> value){
    auto safe=s?validated(*s,side,now):std::nullopt;
    if(!safe){drop();return;}
    if(safe->epoch!=epoch || (snap && (safe->source_ms<snap->source_ms || safe->source_ms-snap->source_ms>200)))drop();
    if(value && (demo || mode!=0 || value->epoch!=safe->epoch || value->time!=safe->source_ms ||
        value->side!=side || safe->observed!=(Hmd|Hand) || !value->wrist.origin || value->result.ok!=1 ||
        !finite(value->wrist.position) || !finite(value->result.shoulder) || !finite(value->result.elbow)))value.reset();
    if(bool(wrist)!=bool(value) || (value && wrist && (value->wrist.origin!=wrist->wrist.origin ||
        value->wrist.level!=wrist->wrist.level)))trail.clear();
    epoch=safe->epoch;
    snap=safe;wrist=value;
    const auto& e=snap->views[mode==3?0:mode];
    if(!trace || (!wrist && !hasPoint(e.state))){trail.clear();return;}
    const auto t=snap->source_ms;
    if(trail.empty() || t>trail.back().first)trail.emplace_back(t,(wrist?wrist->result.elbow:e.point)-snap->head);
    while(trail.size()>72 || (!trail.empty() && t-trail.front().first>1350))trail.pop_front();
}
struct FrameBytes{std::array<std::uint8_t,480> bytes;};
extern "C" FrameBytes nyades_replay(u32 side,u32 index);
constexpr u32 CLIP_MS=6597;
inline void Ui::tick(u32 ms){
    if(!demo)return;
    const auto period=clip?CLIP_MS:PERIOD;
    if(!paused)at=(at+ms%period)%period;
    auto f=clip?std::bit_cast<Snapshot>(nyades_replay(side,(2*at+1)/203)):fixture(side,at);
    sample(f,f.source_ms);
}
inline void Ui::event(const vr::VREvent_t& e){
    auto type=e.eventType;
    if(type==vr::VREvent_MouseLeave || type==vr::VREvent_OverlayHidden || type==vr::VREvent_DashboardDeactivated){
        cancel();
        if(type!=vr::VREvent_MouseLeave)drop();
        return;
    }
    if(type!=vr::VREvent_MouseMove && type!=vr::VREvent_MouseButtonUp && type!=vr::VREvent_MouseButtonDown)return;
    auto& m=e.data.mouse;
    if(pressed!=None && (e.trackedDeviceIndex!=owner || m.cursorIndex!=cursor))return;
    if(type!=vr::VREvent_MouseMove && m.button!=vr::VRMouseButton_Left)return;
    if(!std::isfinite(m.x) || !std::isfinite(m.y)){cancel();return;}
    hot=hit({m.x,H-m.y},demo);
    if(auto next=recovery();next!=None && hot==None){
        const auto b=rect(next);
        if(m.x>=b.x && m.x<b.x+b.w && H-m.y>=b.y && H-m.y<b.y+b.h)hot=next;
    }
    if((standalone && hot==Live) || (hot==Trace && !supportsTrace()))hot=None;
    if(type==vr::VREvent_MouseButtonDown){
        if(pressed!=None || hot==None)return;
        pressed=hot;owner=e.trackedDeviceIndex;cursor=m.cursorIndex;
    }
    if(pressed==Scrub){
        auto r=rect(Scrub);paused=true;
        const auto period=clip?CLIP_MS:PERIOD;
        const float frac=std::clamp((m.x-r.x)/r.w,0.f,1.f);
        at=static_cast<u32>(frac*float(period));
        if(at>=period)at=period-1;
        if(H-m.y>=r.y && H-m.y<r.y+46){
            const auto part=std::min(2u,u32(frac*3));
            constexpr u32 anchor[2][3]={{1450,4500,7400},{1500,4669,6280}};
            at=anchor[clip?1:0][part];
        }
        drop();
    }
    if(type!=vr::VREvent_MouseButtonUp)return;
    auto action=pressed==hot?pressed:None;
    pressed=None;owner=cursor=Invalid;
    // A teaching hand and solver are not live routing preferences.
    // Capture once, including the empty-state shortcut; preserve them when
    // switching between the two kinds of examples.
    if(!demo && (action==Demo || action==Replay || action==RecoverDemo)){
        liveSide=side;liveMode=mode;
    }
    switch(action){
    case RecoverDemo:
        drop();demo=true;clip=false;at=3400;paused=false;mode=3;break;
    case RecoverBase:mode=0;trail.clear();break;
    case Demo:case Live:case Replay:
        if(demo!=(action!=Live) || clip!=(action==Replay)){
            drop();demo=action!=Live;clip=action==Replay;at=0;paused=false;
            if(demo)mode=3;
            else {side=liveSide;mode=liveMode;}
        }
        break;
    case Base:case Torso:case Hybrid:case Compare:mode=u32(action-Base);trail.clear();break;
    case Left:case Right:if(side!=u32(action-Left)){side=u32(action-Left);drop();}break;
    case TurnHome:case Front:case Top:
        top=action==Top;oblique=action==TurnHome;orbit=0;break;
    case TurnLeft:case TurnRight:
        orbit=(orbit+(action==TurnLeft?23:1))%24;break;
    case Trace:trace=!trace;trail.clear();break;
    case Locus:locus=!locus;break;
    case Pause:paused=!paused;break;
    default:break;
    }
}
}
