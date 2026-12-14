#pragma once
#include "model.hpp"
#include <cstring>
namespace ny {
class Inbox {
    FrameBytes buffer{};
    size_t tail=0;
    struct History {
        std::optional<Snapshot> recent;
        u64 epoch=0,capture=0,optical=0,withdrawn=0;
        void revoke(u64 now){
            recent.reset();
            withdrawn=std::max(withdrawn,now);
        }
        void accept(const Snapshot& raw,u64 now){
            // The sender's generation increases on each role/optical restart.
            // Keep the high-water marks even after dropping a bad snapshot.
            recent.reset();
            auto s=validated(raw,raw.side,now);
            if(!s || s->source_ms<s->optical_age_ms)return;
            const auto observed=s->source_ms-s->optical_age_ms;
            if(s->epoch<epoch || s->source_ms<=capture || observed<=optical || observed<=withdrawn)return;
            epoch=s->epoch; capture=s->source_ms; optical=observed; recent=*s;
        }
    };
    std::array<History,2> stream{};
    static bool after(const Snapshot& s,u64 barrier){
        // Times attached to the packet are publication time + observation
        // ages. A frame composed after a rebind may still predate the rebind.
        if(s.source_ms<=barrier)return false;
        const auto room=s.source_ms-barrier;
        if(s.optical_age_ms>=room || ((s.observed&Watch) && s.d3_age_ms>=room)
           || ((s.observed&Waist) && s.waist_age_ms>=room))return false;
        for(const auto& e:s.views)if(hasModel(e.state) && e.oldest_age_ms>=room)return false;
        return true;
    }
public:
    void clear(){tail=0;for(auto& channel:stream)channel.recent.reset();}
    void push(const std::uint8_t* bytes,size_t count,u64 now){
        while(count){
            const auto used=std::min(count,buffer.bytes.size()-tail);
            std::memcpy(buffer.bytes.data()+tail,bytes,used);tail+=used;bytes+=used;count-=used;
            if(tail!=buffer.bytes.size())continue;
            tail=0;
            const auto next=std::bit_cast<Snapshot>(buffer);
            if(next.side>1 || !next.epoch){
                for(auto& channel:stream)channel.revoke(now);
                continue;
            }
            stream[next.side].accept(next,now);
        }
    }
    std::optional<Snapshot> match(const Snapshot& optical,u64 now,u64 notBefore)const{
        if(optical.side>1 || !optical.epoch)return {};
        const auto& channel=stream[optical.side];
        if(!channel.recent)return {};
        const auto& candidate=*channel.recent;
        if(!after(candidate,std::max(channel.withdrawn,notBefore)) ||
            distance(optical.head,candidate.head)>.10f || distance(optical.hand,candidate.hand)>.15f)return {};
        auto fresh=validated(candidate,optical.side,now);
        if(!fresh || !(fresh->observed&(Waist|Watch)))return {};
        // Preserve the remote generation. Loop::reset handles the local one;
        // source transitions explicitly drop trails even if the IDs coincide.
        return fresh;
    }
};
}
