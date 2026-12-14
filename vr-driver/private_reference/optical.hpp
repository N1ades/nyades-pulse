#pragma once
#include "../nyades_pulse_elbow/gate.hpp"
#include <algorithm>
#include <cmath>

namespace nyades::reference {
using elbow::Tick;
using elbow::ms;
using elbow::Hand;
using Digest=std::array<std::uint8_t,32>;
using V=std::array<double,3>;
using Q=std::array<double,4>; // x,y,z,w
struct Rigid{V t;Q q;}; // Unverified trial only. writer_from_standing.
inline constexpr Tick max_query=5*ms, max_age=50*ms;
#ifdef NYADES_FOREARM_OUTPUT
// A deliberately armed foreground beta, not an always-on provider lease.
inline constexpr Tick trial_span=30*60*1000*ms;
#else
inline constexpr Tick trial_span=15000*ms;
#endif
inline constexpr auto valid_side(Hand h) noexcept {return h==Hand::Left || h==Hand::Right;}
inline auto present(const Digest& d) noexcept {return std::any_of(d.begin(),d.end(),[](auto n){return n!=0;});}
inline auto norm(V p) noexcept -> double {return std::hypot(p[0],p[1],p[2]);}
inline auto add(V a,const V& b) noexcept -> V {for(std::size_t i=0;i<3;++i)a[i]+=b[i];return a;}
inline auto sub(V a,const V& b) noexcept -> V {for(std::size_t i=0;i<3;++i)a[i]-=b[i];return a;}
inline auto mul(Q a,Q b) noexcept -> Q {
    return {a[3]*b[0]+a[0]*b[3]+a[1]*b[2]-a[2]*b[1],
            a[3]*b[1]-a[0]*b[2]+a[1]*b[3]+a[2]*b[0],
            a[3]*b[2]+a[0]*b[1]-a[1]*b[0]+a[2]*b[3],
            a[3]*b[3]-a[0]*b[0]-a[1]*b[1]-a[2]*b[2]};
}
inline auto dq(const Q& q, const Q& r) noexcept -> double {
    double sum=0.;
    for(std::size_t i=0;i<q.size();++i)sum+=q[i]*r[i];
    return sum;
}
inline auto unit(const Q& q) noexcept -> bool {return std::abs(dq(q,q)-1.)<=1e-5;}
inline auto normalized(Q q) noexcept -> Q {
    const auto n=std::sqrt(dq(q,q));
    for(auto& d:q)d/=n;
    return q;
}
inline auto point(const Rigid& a,V p) noexcept -> V {
    const auto q=normalized(a.q);const Q r=mul(mul(q,{p[0],p[1],p[2],0.}),{-q[0],-q[1],-q[2],q[3]});
    return add(a.t,{r[0],r[1],r[2]});
}
inline auto relative_now(Tick now,Tick then,Tick limit) noexcept -> bool {return then>0 && now>=then && now-then<limit;}
inline auto is_trial_map(const Rigid& m) noexcept -> bool {return norm(m.t)<=10. && unit(m.q);}
struct Id {
    Hand side{};
    Tick generation{}, universe{}, optical_generation{}, origin{};
    Digest reference{},capture_binding{};
    auto operator==(const Id&) const ->bool =default;
};
struct Arm {Id id;Tick requested;};
struct Captured {
    Id id;
    Tick sequence{}, start{},end{},published{};
    V ref{};
    Q q{};
    V head{};
};
struct ProbePose { Tick sequence{},captured{}; V writer{}; Q q{}; };
struct Submission {Id id; ProbePose pose; Tick at;};
class Gate {
    Hand side_;
    Digest reference_;
    Rigid map_;
    Tick generation_{},accepted_{};
    std::optional<Id> id_;
    std::optional<ProbePose> last_;
public:
    Gate(Hand h,Digest r,Rigid m) noexcept:side_(h),reference_(r),map_(m){}
    void stop() noexcept {id_.reset();last_.reset();accepted_=0;}
    auto arm(const Arm& a,Tick now) noexcept -> bool {
        if(id_ || !valid_side(side_) || !present(reference_) || a.id.side!=side_ ||
           a.id.reference!=reference_ || !a.id.generation || a.id.generation<=generation_ ||
           !a.id.universe || !a.id.optical_generation || !a.id.origin || !present(a.id.capture_binding) ||
           !relative_now(now,a.requested,100*ms) || !is_trial_map(map_))return false;
        id_=a.id; accepted_=now; generation_=a.id.generation;return true;
    }
    auto active(const Id& id,Tick now) const noexcept -> bool {
        return id_ && *id_==id && relative_now(now,accepted_,trial_span);
    }
    auto offer(const Captured& c,Tick now) noexcept -> bool {
        const auto reject=[this]() noexcept{stop();return false;};
        if(!active(c.id,now) || c.sequence<2 || c.start<accepted_ || c.start>c.end ||
           c.end-c.start>max_query || c.published<c.end || c.published>now ||
           !relative_now(now,c.start,max_age) || !unit(c.q) ||
           !(norm(c.head)<25.) || !(norm(c.ref)<25.))return reject();
        const auto head_range=norm(sub(c.ref,c.head));
        if(!(head_range>=.075 && head_range<=1.05))return reject();
        const ProbePose candidate{c.sequence,c.start,point(map_,c.ref),normalized(mul(map_.q,c.q))};
        if(!(norm(candidate.writer)>.03 && norm(candidate.writer)<35.))return reject();
        if(last_){
            if(c.sequence<=last_->sequence || c.start<=last_->captured ||
               c.start-last_->captured>=max_age)return reject();
            const auto dt=static_cast<double>(c.start-last_->captured)*1e-9;
            const auto angle=2*std::acos(std::clamp(std::abs(dq(candidate.q,last_->q)),0.,1.));
            if(norm(sub(candidate.writer,last_->writer))>.015+6.*dt || angle>.1+25.*dt)return reject();
        }
        last_=candidate;return true;
    }
    auto view(Tick now) const noexcept -> std::optional<ProbePose> {
        return last_ && id_ && active(*id_,now) && relative_now(now,last_->captured,max_age) ? last_ : std::nullopt;
    }
};
}
