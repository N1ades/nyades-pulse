#pragma once
#include "model.hpp"
#include <cstring>
namespace ny {
class Inbox {
    FrameBytes buffer{};
    size_t tail=0;
    std::array<std::optional<Snapshot>,2> recent{};
public:
    void clear(){tail=0;recent={};}
    void push(const std::uint8_t* bytes,size_t count,u64 now){
        while(count){
            const auto used=std::min(count,buffer.bytes.size()-tail);
            std::memcpy(buffer.bytes.data()+tail,bytes,used);tail+=used;bytes+=used;count-=used;
            if(tail!=buffer.bytes.size())continue;
            tail=0;
            if(std::ranges::all_of(buffer.bytes,[](auto x){return x==0;})){
                recent={};continue;
            }
            auto next=std::bit_cast<Snapshot>(buffer);
            if(next.side>1){recent={};continue;}
            auto& prev=recent[next.side];
            auto safe=validated(next,next.side,now);
            if(!safe || (prev && safe->source_ms<prev->source_ms))prev.reset();
            else prev=std::move(safe);
        }
    }
    std::optional<Snapshot> match(const Snapshot& optical,u64 now,u64 notBefore)const{
        if(optical.side>1 || !recent[optical.side])return {};
        const auto& candidate=*recent[optical.side];
        if(candidate.source_ms<notBefore || distance(optical.head,candidate.head)>.10f ||
            distance(optical.hand,candidate.hand)>.15f)return {};
        auto fresh=validated(candidate,optical.side,now);
        if(!fresh)return {};
        // Without independently supplied waist/D3 evidence, never displace the local reference.
        if(!(fresh->observed&(Waist|Watch)))return {};
        // Bind source lifetime to a single current SteamVR optical epoch.
        fresh->epoch=optical.epoch;
        return fresh;
    }
};
}
