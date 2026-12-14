// No SteamVR loader, device or interactive window. Exercise the exact overlay hit test.
#include "draw.hpp"
#include <cassert>
namespace ny {
extern "C" FrameBytes nyades_replay(u32, u32) { return {}; }
void click(Ui& ui, float x, float y) {
    vr::VREvent_t e{}; e.trackedDeviceIndex=5;
    e.data.mouse.button=vr::VRMouseButton_Left;
    e.data.mouse.x=x; e.data.mouse.y=H-y;
    e.eventType=vr::VREvent_MouseButtonDown; ui.event(e);
    e.eventType=vr::VREvent_MouseButtonUp; ui.event(e);
}
void save(Frame& f,Ui& ui,const wchar_t* name){
    draw(f,ui);
    assert(!f.overflow && f.opaque() && f.save(name));
}
}
int main() {
    using namespace ny;
    GdiSetup g; assert(g.ok()); Frame f;
    Ui ui;
    save(f,ui,L"01-missing.png");
    click(ui,559,638);
    if(!ui.demo) { std::puts("FAIL: missing input has no route to a demo from the empty card");return 2; }
    assert(!ui.clip && !ui.snap); ui.tick(0);
    save(f,ui,L"02-after-example.png");
    click(ui,920,63); assert(!ui.demo && !ui.snap);
    auto raw=fixture(0,1000); raw.observed=Hmd|Hand;raw.waist={};raw.waist_age_ms=Invalid;
    raw.views[1]=unavailable(NeedWaist);
    ui.sample(raw,raw.source_ms);
    click(ui,963,171); assert(!ui.demo && ui.mode==2);
    save(f,ui,L"03-no-watch.png");
    click(ui,559,638); assert(ui.mode==0 && !ui.demo && ui.snap);
    save(f,ui,L"04-after-base.png");
    click(ui,559,638); assert(ui.mode==0 && !ui.demo);
    click(ui,612,168);assert(ui.mode==1);
    save(f,ui,L"05-no-belt.png");
    click(ui,559,638); assert(ui.mode==0 && !ui.demo);
    click(ui,1359,168); assert(ui.mode==3);
    save(f,ui,L"06-compare-base.png");
    auto both=fixture(0,4500);
    ui.sample(both,both.source_ms);
    save(f,ui,L"07-compare-two.png");
    auto bound=fixture(0,7900); ui.sample(bound,bound.source_ms);
    save(f,ui,L"08-compare-bound.png");
    auto toy=teachingUi();save(f,toy,L"09-teaching.png");
    ui.drop(); ui.mode=1;
    auto stale=raw; stale.observed|=Watch;stale.d3_age_ms=201;
    stale.views[2]=unavailable(Stale); ui.sample(stale,stale.source_ms);
    click(ui,963,171); save(f,ui,L"10-stale.png");
    auto none=raw; none.views[0]=unavailable(Missing);
    ui.sample(none,none.source_ms);click(ui,225,171);save(f,ui,L"11-outside.png");
    click(ui,559,638);assert(ui.demo);
    for(u32 side=0;side<2;side++) for(u32 phase:{1200u,4400u,7500u}) for(u32 mode=0;mode<4;mode++){
        Ui u;u.demo=true;u.side=side;u.mode=mode;u.at=phase;u.tick(0);draw(f,u);
        assert(!f.overflow && f.opaque());
        u.demo=false; draw(f,u); assert(!f.overflow && f.opaque());
    }
    for(u32 live=0;live<2;++live)for(u32 mode=0;mode<4;++mode)for(auto first:{Demo,Replay,RecoverDemo}){
        Ui x;x.side=live;x.mode=mode;
        auto buttonAt=[&](Control key){auto b=rect(key);click(x,b.x+b.w/2,b.y+b.h/2);};
        buttonAt(first);assert(x.demo);
        buttonAt(live?Left:Right);
        buttonAt(first==Replay?Demo:Replay);
        assert(x.side!=live);
        buttonAt(Live);
        if(x.demo || x.side!=live || x.mode!=mode || x.snap || !x.trail.empty()){
            std::puts("FAIL: example leaked a hand or mode into live controls");return 33;
        }
    }
    // A real click must affect the plot, not just the color of a button.
    unsigned traces=0;
    for(u32 at : {1400u,4400u,7400u})for(u32 mode=0;mode<4;mode++){
        Ui u;u.demo=true;u.at=at;u.mode=mode;u.tick(0);draw(f,u);
        auto before=f.pixels;
        click(u,1180,670);draw(f,u);
        unsigned changed=0;
        for(u32 y=320;y<710;++y)for(u32 x=60;x<1064;++x){
            auto pos=y*f.width+x;
            if(f.pixels[pos]!=before[pos])++changed;
        }
        if(!chooseArms(&*u.snap,mode).count){
            if(u.trace)return 31;
        }else if(!u.trace || changed<20){
            std::printf("FAIL: phase %u, mode %u changed %u pixels\n",at,mode,changed);return 32;
        }else ++traces;
    }
    assert(traces==11);
    // The projected joint plus its physical extent must fit the actual crop.
    for(u32 side=0;side<2;side++) for(u32 phase:{1200u,4400u,7500u}) for(int orbit=0;orbit<24;orbit++)
    for(bool top:{false,true}) for(bool toyMode:{false,true}){
        Ui u; u.side=side;u.mode=3;u.orbit=orbit;u.top=top;u.oblique=!top;
        auto rawFrame=fixture(side,phase);
        auto s=toyMode?armToy(rawFrame):rawFrame;
        auto c=armCamera(s,u,{304,516},459.f);
        auto visible=[&](Vec pos,float radius){
            auto point=c.project(pos);
            return std::abs(point.screen.y-516)+point.scale*radius<196 &&
                   std::abs(point.screen.x-304)+point.scale*radius<236;
        };
        if(!visible(s.hand,.04f)||!visible(s.head,.103f)) {
            std::puts("FAIL: controller/head clipped by actual 472x392 card crop");return 3;
        }
        auto poses=chooseArms(&s,3);
        for(u32 j=0;j<poses.count;j++){
            auto a=poses.slot[j];
            assert(visible(a.elbow,.037f) && visible(a.shoulder,.034f));
        }
    }
    assert(!GetModuleHandleW(L"openvr_api.dll"));
    std::puts("PASS: missing→demo, missing watch/belt→base, both branches, 11 frames + 48 label/alpha checks");
}
