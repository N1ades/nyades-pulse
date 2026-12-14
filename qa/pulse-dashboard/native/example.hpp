#pragma once
#include "mesh.hpp"
namespace ny {
// Pure desktop teaching image. This path has no runtime, client, radio,
// sensor records, timer or window. Both hypotheses use a common camera.
constexpr u32 ExampleWidth=1700,ExampleHeight=446;
inline bool drawExample(Frame& f,u32 side,u32 view,u32 tick=0){
    if(f.width!=ExampleWidth || f.height!=ExampleHeight || side>1 || view>2 || tick>=60)return false;
    Ui ui;ui.demo=true;ui.paused=true;ui.side=side;ui.mode=3;
    ui.oblique=view==0;ui.top=view==2;
    // Oscillate within the two-branch segment only. The same transform is
    // applied to both solutions; their distance and link lengths do not vary.
    const auto t=4500.f+1320.f*std::sin(float(tick)*2.f*std::numbers::pi_v<float>/60.f);
    const auto sample=armToy(fixture(side,static_cast<u32>(t)));
    const auto pair=chooseArms(&sample,3);
    if(!pair.many||pair.count!=2)return false;
    PenPlot p(f);
    for(u32 j=0;j<2;j++){
        const auto left=852.f*j;
        p.box({left,0,848,446},panel,26,grid,2);
        auto saved=p.g.Save();
        p.g.SetClip(Gdiplus::RectF(left+6,10,835,426));
        auto c=armCamera(sample,ui,{left+460,223},500.f);
        mannequin(p,sample,ui,c,pair.slot[j]);
        p.g.Restore(saved);
        p.text(j?L"B":L"A",left+50,72,48,armColor(pair.slot[j].type),96,true);
    }
    return !f.overflow && f.opaque();
}
}
