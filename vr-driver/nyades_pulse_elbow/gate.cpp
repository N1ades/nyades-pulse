#include "gate.hpp"
#include <cmath>
#include <algorithm>

namespace nyades::elbow {
namespace {
auto valid_hand(Hand h) noexcept -> bool { return h == Hand::Left || h == Hand::Right; }
auto within(Tick now, Tick start, Tick max_age) noexcept -> bool {
    return start != 0 && max_age != 0 && now >= start && now - start < max_age;
}
auto d2(const std::array<double,3>& a,const std::array<double,3>& b) noexcept -> double {
    double sum=0.;
    for(std::size_t i=0;i<3;++i) { const auto dx=a[i]-b[i]; sum+=dx*dx; }
    return sum;
}
auto rigid(const Frame& f) noexcept -> Failure {
    if (f.reference != Reference::UpperArmTracker) return Failure::Reference;
    for(const auto& part:{f.raw_position_m,f.raw_head_m,f.raw_wrist_m}) {
        for(double x:part) if(!std::isfinite(x) || std::abs(x)>64.) return Failure::Envelope;
    }
    const auto wrist_distance=d2(f.raw_position_m,f.raw_wrist_m);
    if(wrist_distance<.08*.08 || wrist_distance>.75*.75 || d2(f.raw_position_m,f.raw_head_m)>1.35*1.35) return Failure::Envelope;
    double norm=0.;
    for (double q : f.raw_rotation_xyzw) { if(!std::isfinite(q)) return Failure::Orientation; norm += q*q; }
    return std::abs(norm - 1.) <= .0001 ? Failure::None : Failure::Orientation;
}
auto continuous(const Frame& old,const Frame& f) noexcept -> bool {
    if(f.optical<=old.optical) return false;
    const auto dt=static_cast<double>(f.optical-old.optical)*1e-9;
    // Protective transport bounds, not statements about D3 precision.
    const auto max_distance=.04+10.*dt;
    if(d2(old.raw_position_m,f.raw_position_m)>max_distance*max_distance) return false;
    double dot=0., a=0., b=0.;
    for(std::size_t i=0;i<4;++i) {
        const auto x=old.raw_rotation_xyzw[i],y=f.raw_rotation_xyzw[i];
        dot+=x*y;a+=x*x;b+=y*y;
    }
    const auto angle=2.*std::acos(std::clamp(std::abs(dot)/std::sqrt(a*b),0.,1.));
    return angle<=.0873+26.2*dt;
}
}
auto Gate::eligible(const Evidence& e) const noexcept -> bool {
    const auto& l=e.lease;
    return valid_hand(l.hand) && l.channel && l.generation && l.watch_session && l.watch_stream
        && l.optical_epoch && l.origin_epoch && l.mount_profile && e.claim==Claim::VerifiedHardware
        && e.authenticated && e.on_wrist && e.mapped_time && e.independent_origin && e.exclusive_role;
}
auto Gate::time_ok(const Frame& f,Tick now) const noexcept -> bool {
    return f.imu_lower>=armed_at_ && f.imu_lower<=f.imu_upper && f.imu_upper<=f.packet_arrival
        && f.imu_upper-f.imu_lower<=limits_.mapping_error
        && f.packet_arrival<=f.fused && f.optical==f.fused && f.fused<=f.emitted && f.emitted<=now
        && within(now,f.fused,limits_.fused_age) && within(now,f.optical,limits_.optical_age)
        && within(now,f.imu_lower,limits_.imu_age) && within(now,f.packet_arrival,limits_.packet_age);
}
auto Gate::advance(const Evidence& e,Tick now) noexcept -> bool {
    if (now==0 || now<checked_at_ || !lease_ || !eligible(e) || e.lease!=*lease_) {
        denied_=now==0 || now<checked_at_ ? Failure::NoClock : Failure::Lease;
        stop();
        return false;
    }
    checked_at_=now;
    return true;
}
auto Gate::begin(const Evidence& e,Tick now) noexcept -> bool {
    const auto& l=e.lease;
    // Timing numbers are deployment policy, not a way to turn an unknown clock into evidence.
    if (!limits_.fused_age || limits_.fused_age>100*ms || !limits_.optical_age
        || limits_.optical_age>100*ms || !limits_.imu_age || limits_.imu_age>250*ms
        || !limits_.packet_age || limits_.packet_age>limits_.imu_age || limits_.mapping_error>limits_.imu_age
        || !now || now<checked_at_ || lease_ || !eligible(e) || l.channel<last_channel_
        || (l.channel==last_channel_ && l.generation<=last_generation_)) return false;
    denied_=Failure::None;
    lease_=l;
    last_channel_=l.channel;
    last_generation_=l.generation;
    armed_at_=checked_at_=now;
    sequence_=optical_=imu_lower_=imu_upper_=packet_arrival_=0;
    return true;
}
auto Gate::offer(const Frame& f,const Evidence& e,Tick now) noexcept -> bool {
    if (!advance(e,now)) return false;
    const auto old_expired=(pending_ && !time_ok(*pending_,now)) || (committed_ && !time_ok(*committed_,now));
    const auto imu_progress_ok=imu_lower_==0 ||
        (f.imu_lower==imu_lower_ && f.imu_upper==imu_upper_ && f.packet_arrival==packet_arrival_) ||
        (f.imu_lower>imu_lower_ && f.imu_upper>imu_upper_ && f.packet_arrival>=packet_arrival_);
    const auto* previous=pending_ ? &*pending_ : committed_ ? &*committed_ : nullptr;
    denied_=Failure::None;
    if(f.lease!=*lease_) denied_=Failure::Lease;
    else if(old_expired || !time_ok(f,now)) denied_=Failure::Time;
    else if(!imu_progress_ok || f.sequence<=sequence_ || f.optical<=optical_) denied_=Failure::Sequence;
    else if(const auto check=rigid(f); check!=Failure::None) denied_=check;
    else if(previous && !continuous(*previous,f)) denied_=Failure::Jump;
    if(denied_!=Failure::None) {
        stop();
        return false;
    }
    sequence_=f.sequence;
    optical_=f.optical;
    imu_lower_=f.imu_lower;
    imu_upper_=f.imu_upper;
    packet_arrival_=f.packet_arrival;
    pending_=f;
    return true;
}
auto Gate::next(const Evidence& e,Tick now) noexcept -> std::optional<Frame> {
    if (!advance(e,now)) return {};
    if ((pending_ && !time_ok(*pending_,now)) || (committed_ && !time_ok(*committed_,now))) {
        denied_=Failure::Time;
        stop();
        return {};
    }
    if (!pending_) return {};
    committed_=pending_;
    pending_.reset();
    return committed_;
}
auto Gate::view(Tick now) const noexcept -> std::optional<Frame> {
    if (lease_ && committed_ && now>=checked_at_ && time_ok(*committed_,now)) return committed_;
    return {};
}
void Gate::stop() noexcept {
    lease_.reset();
    pending_.reset();
    committed_.reset();
}
}
