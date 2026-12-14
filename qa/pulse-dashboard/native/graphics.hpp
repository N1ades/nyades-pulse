#pragma once
#include "device.hpp"
#include "model.hpp"
#include <numbers>
namespace ny {
using Ink=u32;
constexpr Ink bg=0xff0a1018, panel=0xff101923,ink=0xfff0f6ff,soft=0xffafc0d0,grid=0xff21303d,
    cyan=0xff63dfed,teal=0xff81e8c4,gold=0xffffc268,rose=0xfff394b3,purple=0xffc7adff;
enum Shape{Disk,Diamond,Square,Triangle,Ring};
struct PenPlot {
    Frame& frame;
    Gdiplus::Bitmap bm;
    Gdiplus::Graphics g;
    Gdiplus::FontFamily family;
    explicit PenPlot(Frame& f):frame(f),bm(f.image()),g(&bm),family(L"Segoe UI"){
        f.overflow=false;
        g.SetPageUnit(Gdiplus::UnitPixel);
        g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        g.SetTextRenderingHint(Gdiplus::TextRenderingHintAntiAliasGridFit);
        g.Clear(Gdiplus::Color(bg));
    }
    void line(Pt a,Pt b,Ink color,float w=2,bool dash=false){
        Gdiplus::Pen p(Gdiplus::Color(color),w);
        p.SetLineCap(Gdiplus::LineCapRound,Gdiplus::LineCapRound,Gdiplus::DashCapRound);
        if(dash)p.SetDashStyle(Gdiplus::DashStyleDash);
        g.DrawLine(&p,a.x,a.y,b.x,b.y);
    }
    void box(Rect b,Ink fill,float r=0,Ink edge=0,float w=2){
        Gdiplus::SolidBrush brush{Gdiplus::Color(fill)};
        if(r<=0){g.FillRectangle(&brush,b.x,b.y,b.w,b.h);return;}
        Gdiplus::GraphicsPath path;
        float d=r*2,x=b.x+b.w-d,y=b.y+b.h-d;
        path.AddArc(b.x,b.y,d,d,180.f,90.f);path.AddArc(x,b.y,d,d,270.f,90.f);
        path.AddArc(x,y,d,d,0.f,90.f);path.AddArc(b.x,y,d,d,90.f,90.f);
        path.CloseFigure();g.FillPath(&brush,&path);
        if(edge){Gdiplus::Pen p(Gdiplus::Color(edge),w);g.DrawPath(&p,&path);}
    }
    void marker(Pt a,float r,Ink color,Shape shape){
        Gdiplus::SolidBrush cut{Gdiplus::Color(bg)},fill{Gdiplus::Color(color)};
        Gdiplus::Pen p(Gdiplus::Color(color),std::max(3.f,r*.3f));
        p.SetLineJoin(Gdiplus::LineJoinRound);
        if(shape==Disk || shape==Ring){
            g.FillEllipse(&cut,a.x-r-2,a.y-r-2,2*r+4,2*r+4);
            if(shape==Disk)g.FillEllipse(&fill,a.x-r,a.y-r,2*r,2*r);
            else g.DrawEllipse(&p,a.x-r,a.y-r,2*r,2*r);
            return;
        }
        Gdiplus::PointF points[4]={{a.x,a.y-r},{a.x+r,a.y},{a.x,a.y+r},{a.x-r,a.y}};
        if(shape==Square){points[0]={a.x-r,a.y-r};points[1]={a.x+r,a.y-r};points[2]={a.x+r,a.y+r};points[3]={a.x-r,a.y+r};}
        if(shape==Triangle){points[1]={a.x+r,a.y+r*.8f};points[2]={a.x-r,a.y+r*.8f};}
        int count=shape==Triangle?3:4;
        g.FillPolygon(&cut,points,count);g.DrawPolygon(&p,points,count);
    }
    void text(std::wstring_view label,float x,float mid,float size,Ink color,float width,bool bold=false,int align=0){
        if(!label.size())return;
        using namespace Gdiplus;
        SolidBrush brush{Color(color)};
        StringFormat fmt(StringFormat::GenericTypographic());
        fmt.SetFormatFlags(StringFormatFlagsNoWrap|StringFormatFlagsNoClip);
        fmt.SetAlignment(align==1?StringAlignmentCenter:align==2?StringAlignmentFar:StringAlignmentNear);
        fmt.SetLineAlignment(StringAlignmentCenter);
        for(float px=size;px>=std::min(size,23.f);px-=1.f){
            Font f(&family,px,bold?FontStyleBold:FontStyleRegular,UnitPixel);
            RectF measured;
            g.MeasureString(label.data(),int(label.size()),&f,PointF(0,0),&fmt,&measured);
            if(measured.Width<=width+1 || px<=std::min(size,23.f)){
                if(measured.Width>width+1){
                    std::fwprintf(stderr,L"label overflow %.1f / %.1f: %.*ls\n",measured.Width,width,int(label.size()),label.data());
                    frame.overflow=true;
                }
                g.DrawString(label.data(),int(label.size()),&f,PointF(x,mid),&fmt,&brush);
                return;
            }
        }
    }
};
inline std::wstring metres(float metres3d){
    auto tenths=static_cast<int>(std::lround(1000*metres3d));
    return std::to_wstring(tenths/10)+L","+std::to_wstring(tenths%10)+L" см";
}
inline std::wstring seconds(u32 ms){
    return std::to_wstring(ms/1000)+L","+std::to_wstring(ms%1000/100)+L" с";
}
inline void drawIcon(Frame& frame){
    PenPlot p(frame);
    p.box({4,4,248,248},0xff101e2b,50);
    p.line({54,80},{137,180},gold,15);p.line({137,180},{203,58},gold,15);
    p.marker({54,80},18,soft,Ring);p.marker({137,180},22,gold,Diamond);p.marker({203,58},20,cyan,Disk);
}
inline void drawPoster(Frame& frame){
    PenPlot p(frame);
    p.text(L"Nyades   /   Локоть",W/2,H/2-36,53,ink,1200,true,1);
    p.text(L"Предпросмотр без передачи в игру",W/2,H/2+45,33,soft,1200,false,1);
}
inline void button(PenPlot& p,const Ui& ui,Control c,std::wstring_view label,bool selected,bool check=false){
    auto b=rect(c);
    bool focus=ui.hot==c,press=ui.pressed==c;
    Ink fill=press?0xff285360:selected?0xff173842:focus?0xff223649:0xff16222f;
    Ink stroke=focus?ink:selected?cyan:0xff344555;
    p.box(b,fill,17,stroke,focus?4.f:2.f);
    float center=b.x+b.w*.5f;
    if(check){
        float x=b.x+32,y=b.y+b.h*.5f;
        p.box({x-12,y-12,24,24},selected?cyan:fill,6,selected?cyan:soft,2.f);
        if(selected){p.line({x-7,y},{x-2,y+5},bg,3.8f);p.line({x-2,y+5},{x+7,y-6},bg,3.8f);}
        center+=18;
    }
    p.text(label,center,b.y+b.h*.5f-1,31,selected?cyan:ink,b.w-(check?62.f:22.f),selected,1);
    if(selected && !check)p.line({center-26,b.y+b.h-9},{center+26,b.y+b.h-9},cyan,4);
}
struct View {
    Vec head;
    bool top;
    Pt center;
    float zoom;
    Pt operator()(Vec v)const{
        auto q=project(v,head,top);
        return {center.x+q.x*zoom,center.y+q.y*zoom};
    }
};
struct Extent {
    float minX=0,maxX=0,minY=0,maxY=0;
    void include(const Snapshot& s,bool top){
        auto gather=[&](Vec v){auto q=project(v,s.head,top);
            minX=std::min(minX,q.x);maxX=std::max(maxX,q.x);
            minY=std::min(minY,q.y);maxY=std::max(maxY,q.y);};
        gather(s.hand);
        if(s.observed&Waist)gather(s.waist);
        for(auto& e:s.views)if(hasModel(e.state)){
            gather(e.shoulder);if(hasPoint(e.state))gather(e.point);
            for(u32 j=0;j<e.n;j++)gather(e.choices[j]);
            auto span=s.hand-e.shoulder;
            auto n=distance(span,{});if(n<.00001f)continue;
            auto axis=span*(1.f/n);
            auto first=hasPoint(e.state)?e.point:e.choices[0];
            auto center=e.shoulder+axis*dot(first-e.shoulder,axis);
            auto a=first-center,b=cross(axis,a);
            auto delta=Vec{std::hypot(a.x,b.x),std::hypot(a.y,b.y),std::hypot(a.z,b.z)};
            gather(center+delta);gather(center-delta);
        }
    }
    View fit(Vec head,bool top)const{
        auto z=std::min(1.48f,std::min(550.f/std::max(1.f,maxX-minX),366.f/std::max(1.f,maxY-minY)));
        return {head,top,{560-(minX+maxX)*z*.5f,522-(minY+maxY)*z*.5f},z};
    }
};
inline View viewFor(const Snapshot& s,const Ui& ui){
    // Both hands and all variants get one reference grid per clip/projection.
    // Measured positions remain in standing coordinates relative to the HMD.
    if(ui.demo){
        static const auto extents=[]{
            std::array<Extent,8> result{};
            for(u32 clip=0;clip<=1;clip++)for(u32 side=0;side<=1;side++){
                for(u32 n=0;n<(clip?65u:360u);n++){
                    auto a=clip?std::bit_cast<Snapshot>(nyades_replay(side,n)):fixture(side,n*25);
                    auto f=validated(a,side,a.source_ms);
                    if(f)for(u32 t=0;t<=1;t++)result[clip*4+side*2+t].include(*f,t!=0);
                }
            }
            return result;
        }();
        return extents[(ui.clip?4u:0u)+ui.side*2+(ui.top?1u:0u)].fit(s.head,ui.top);
    }
    Extent extent;extent.include(s,ui.top);
    return extent.fit(s.head,ui.top);
}
inline void locus(PenPlot& p,View v,Vec a,Vec b,Vec e){
    auto r=b-a;const float norm=distance(a,b);if(norm<.0001f)return;
    auto n=r*(1.f/norm),center=a+n*dot(e-a,n),u=e-center,w=cross(n,u);
    Gdiplus::PointF poly[129]{};
    for(int i=0;i<=128;i++){
        float rad=float(i)*(std::numbers::pi_v<float>/64);
        Pt next=v(center+u*std::cos(rad)+w*std::sin(rad));
        poly[i]={next.x,next.y};
    }
    for(auto spec:{std::pair<Ink,float>(0x2dffc268,13.f),std::pair<Ink,float>(0xb0ffc268,2.4f)}){
        Gdiplus::Pen brush(Gdiplus::Color(spec.first),spec.second);brush.SetLineJoin(Gdiplus::LineJoinRound);
        p.g.DrawLines(&brush,poly,129);
    }
}
}
