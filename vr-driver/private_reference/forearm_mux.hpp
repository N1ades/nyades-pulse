#pragma once
#include "authority.hpp"
namespace nyades::reference {
// One tracked device, two independent authenticated listeners, one lease.
// The selectors are touched only on the Provider thread (or its own reentry).
class ForearmMux final: public Feed {
    LocalFeed bootstrap_, publish_;
    unsigned selected_{};
    Closed bootstrap_closed_;
    static constexpr Tick which(Tick t,unsigned m) noexcept {
        return t && t<(UINT64_MAX>>2) ? (t<<2)|m : 0;
    }
    auto chosen() noexcept ->LocalFeed& {return selected_==1?bootstrap_:publish_;}
public:
    ForearmMux(LocalPolicy boot, LocalPolicy game,Closed check) noexcept:
      bootstrap_(std::move(boot)),publish_(std::move(game)),bootstrap_closed_(check){}
    void listen() noexcept override {bootstrap_.listen();publish_.listen();}
    void suspend() noexcept override {
        selected_=0;bootstrap_.suspend();publish_.suspend();
    }
    auto poll() noexcept ->Packet override {
        if(selected_){
            auto p=chosen().poll();
            p.token=which(p.token,selected_);
            return p;
        }
        auto b=bootstrap_.poll(),p=publish_.poll();
        if(b.arm && p.arm){suspend();return {};}
        if(!b.arm && !p.arm)return {};
        selected_=b.arm?1u:2u;
        auto out=b.arm?b:p;out.token=which(out.token,selected_);return out;
    }
    void accept(const Id& id,Tick now) noexcept override {
        if(selected_)chosen().accept(id,now);
    }
    void submitted(const Submission& p) noexcept override {
        if(selected_)chosen().submitted(p);
    }
    auto active(const Id& id,Tick now) noexcept ->bool override {
        return selected_ && allowed() && chosen().active(id,now);
    }
    auto version() const noexcept ->Tick override {
        return selected_==1?which(bootstrap_.version(),1):selected_==2?which(publish_.version(),2):0;
    }
    auto allowed() const noexcept ->bool {
        return selected_!=1 || (bootstrap_closed_ && bootstrap_closed_());
    }
};
}
