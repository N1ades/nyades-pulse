#pragma once
#include "mesh.hpp"
namespace ny {
inline std::wstring_view caption(ChoiceKind type){
    switch(type){
        case BranchA:return L"А  ·  Локоть ниже";
        case BranchB:return L"Б  ·  Локоть в сторону";
        case BaseArm:return L"Шлем и контроллер";
        case WaistArm:return L"С поясом";
        case BoundArm:return L"С часами D3";
        default:return L"Оценки пока нет";
    }
}
inline std::wstring_view stateText(const Snapshot* s,u32 mode){
    if(!s)return L"Движение не показано без свежих данных.";
    auto h=s->views[2].state,t=s->views[1].state,base=s->views[0].state;
    if(mode>=2 && h==Many)return L"Кисть на месте. Локоть меняет положение.";
    if((mode==2 || mode==3) && h==Bound)return L"Данные D3 сужают область, но не измеряют локоть.";
    if(mode==1 || (mode==3 && t==Inferred)){
        return t==Inferred?L"Пояс уточняет оценку плеча. Локоть всё ещё расчётный.":L"Нет подтверждённых данных пояса.";
    }
    if(mode==2){
        if(h==Stale)return L"Данные D3 устарели. Вариант скрыт.";
        return (s->observed&Watch)?L"Данных D3 пока мало для оценки.":L"Нет данных часов D3.";
    }
    if(base==Inferred)return L"Видны шлем и кисть. Плечо и локоть рассчитаны.";
    return L"Виден контроллер. Свежей оценки локтя нет.";
}
inline void drawPlot(PenPlot& p,const Ui& ui,bool offline){
    p.box({42,247,1035,569},panel,22);
    if(!ui.snap){
        p.text(offline||ui.demo?L"Нет свежего кадра":L"Не видно шлем или контроллер",559,475,42,ink,952,true,1);
        p.text(ui.demo?L"Перемотай запись или включи учебный пример.":L"Когда появятся данные, здесь будет 3D-рука.",559,539,30,soft,930,false,1);
        p.text(ui.demo?L"Прошлая поза не подставляется.":L"Без сигнала позу не угадываем.",559,585,26,soft,930,false,1);
        return;
    }
    bool toy=ui.demo&&!ui.clip;
    const auto s=toy?armToy(*ui.snap):*ui.snap;
    auto pair=chooseArms(&s,ui.mode);
    auto dual=pair.count==2;
    for(u32 j=0;j<(dual?2u:1u);j++){
        auto a=pair.slot[j];
        const auto left=dual?56.f+j*511.f:56.f, wide=dual?496.f:1007.f;
        const auto mid=left+wide/2;
        const Rect card{left,261,wide,468};
        p.box(card,0xff101f2a,18,0xff243745,1.f);
        const auto saved=p.g.Save();
        p.g.SetClip(Gdiplus::RectF(card.x+12,320,card.w-24,392));
        auto c=armCamera(s,ui,{mid,539},dual?459.f:500.f);
        mannequin(p,s,ui,c,a);
        p.g.Restore(saved);
        p.line({left+18,317},{left+wide-18,317},0xff223747,1.5f);
        const auto title=pair.many&&!toy?(j==0?L"А  ·  Первая ветвь":L"Б  ·  Вторая ветвь"):caption(a.type);
        p.text(title,mid,289,32,armColor(a.type),wide-40,true,1);
        if(!dual){
            p.marker({101,377},10,cyan,Disk);
            p.text(L"Контроллер",122,376,25,cyan,255,true);
            p.marker({101,424},10,soft,Ring);
            p.text(L"Плечо · модель",122,423,25,soft,255);
        }
    }
    p.text(stateText(&s,ui.mode),72,758,31,pair.many?ink:soft,975,true);
    if(pair.many && toy){
        const auto delta=distance(pair.slot[0].elbow,pair.slot[1].elbow);
        p.text(L"Бирюзовый · контроллер   /   разница между локтями "+metres(delta),72,797,24,cyan,975);
    }else{
        p.text(L"Бирюзовый · контроллер     Цветная рука · расчёт",72,797,24,cyan,975);
    }
}
inline void draw(Frame& f,const Ui& ui,bool offline=false){
    PenPlot p(f);
    p.line({54,56},{80,87},gold,5);p.line({80,87},{104,43},gold,5);
    p.marker({54,56},6,soft,Ring);p.marker({80,87},8,gold,Diamond);p.marker({104,43},7,cyan,Disk);
    p.text(L"Локоть · 3D",134,64,49,ink,301,true);
    p.text(L"Pulse  /  Просмотр",454,46,29,cyan,374,true);
    p.text(L"Не меняет позу в игре",454,84,25,soft,374);
    if(!ui.standalone && !offline)button(p,ui,Live,L"SteamVR",!ui.demo);
    button(p,ui,Demo,L"Учебный пример",ui.demo&&!ui.clip);
    button(p,ui,Replay,L"Повтор rc.28",ui.clip||offline);
    button(p,ui,Base,L"Шлем и контроллер",ui.mode==0);
    button(p,ui,Torso,L"С поясом",ui.mode==1);
    button(p,ui,Hybrid,L"С часами D3",ui.mode==2);
    button(p,ui,Compare,L"Сравнить",ui.mode==3);
    drawPlot(p,ui,offline);
    p.text(L"Рука",1116,266,28,soft,280);
    button(p,ui,Left,L"Левая",ui.side==0);
    button(p,ui,Right,L"Правая",ui.side==1);
    p.text(L"Ракурс  /  вращение",1116,395,28,soft,442);
    button(p,ui,TurnHome,L"3/4",ui.oblique&&ui.orbit==0);
    button(p,ui,Front,L"Спереди",!ui.oblique&&!ui.top&&ui.orbit==0);
    button(p,ui,Top,L"Сверху",ui.top&&ui.orbit==0);
    button(p,ui,TurnLeft,L"←   Повернуть",false);
    button(p,ui,TurnRight,L"Повернуть   →",false);
    button(p,ui,Trace,L"След",ui.trace,true);
    button(p,ui,Locus,L"Кольцо",ui.locus,true);
    p.line({1116,729},{1558,729},grid);
    if(ui.demo&&!ui.clip){
        p.text(L"Учебный пример",1116,762,31,gold,442,true);
        p.text(L"Данные вымышлены",1116,801,27,soft,442);
    }else if(ui.clip||offline){
        p.text(L"Офлайн  /  rc.28",1116,762,31,gold,442,true);
        p.text(L"Синтетические данные",1116,801,27,soft,442);
    }else{
        p.text(L"SteamVR  /  просмотр",1116,762,31,ui.snap?teal:soft,442,true);
        p.text(ui.snap?L"Данные текущей сессии":L"Нет свежего сигнала",1116,801,27,soft,442);
    }
    p.line({42,838},{1558,838},grid);
    if(ui.demo){
        button(p,ui,Pause,ui.paused?L"Пуск":L"Пауза",false);
        auto b=rect(Scrub);const auto y=b.y+72,x=b.x+b.w*float(ui.at)/float(ui.clip?CLIP_MS:PERIOD);
        const wchar_t* stages[][3]={{L"1   Что видим",L"2   Два решения",L"3   Ограничение"},{
            L"1   Данные",L"2   Две ветви",L"3   Потеря входа"}};
        unsigned section=ui.clip?(!ui.snap?2u:ui.snap->views[2].state==Many?1u:0u):ui.at/3000;
        for(unsigned i=0;i<3;i++){
            const auto pos=b.x+i*b.w/3;auto col=i==section?ink:soft;
            p.text(stages[ui.clip?1:0][i],pos+14,b.y+23,26,col,310,i==section);
            if(!ui.clip)p.line({pos+5,y},{pos+b.w/3-5,y},0xff405265,10);
            if(!ui.clip && x>pos+5)p.line({pos+5,y},{std::min(pos+b.w/3-5,x),y},cyan,10);
        }
        if(ui.clip){
            p.line({b.x,y},{b.x+b.w,y},0xff405265,10);p.line({b.x,y},{x,y},cyan,10);
            for(float mark:{1500.f,4669.f,6280.f}){auto a=b.x+b.w*mark/CLIP_MS;p.line({a,y-9},{a,y+9},ink,3);}
        }
        p.marker({x,y},ui.hot==Scrub?19.f:14.f,ink,Disk);
        p.text(seconds(ui.at)+(ui.clip?L" / 6,6 с":L" / 9 с"),1558,b.y+51,32,ink,252,true,2);
    }else{
        auto& snap=ui.snap;
        p.text(offline?L"Время сценария":L"Источник",42,875,25,soft,315);
        p.text(offline?L"Файл rc.28":L"Данные SteamVR",42,927,29,ink,310,true);
        for(unsigned i=0;i<3;i++){
            auto state=snap?snap->views[i].state:Missing;
            auto col=i==0?gold:i==1?rose:purple;
            auto pos=398+395.f*i;
            p.text(i==0?L"База":i==1?L"С поясом":L"С часами D3",pos,875,26,col,375,true);
            const wchar_t* status[]={L"Нет оценки",L"Пояс не определён",L"Нет данных D3",L"Две ветви",L"Узкая область",L"Данные устарели",L"Расчётная точка"};
            p.text(status[state],pos,927,30,hasModel(state)?ink:soft,365);
        }
    }
}
}
