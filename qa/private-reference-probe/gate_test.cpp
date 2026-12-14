#include "../../vr-driver/private_reference/optical.hpp"
#include <cstdio>
#include <cstdlib>
#include <cmath>

using namespace nyades::reference;
static unsigned assertions{};
#define C(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL %d %s\n",__LINE__,#x); std::exit(2);} } while(false)

static auto digest(std::uint8_t v) -> Digest { Digest r{};r.fill(v);return r; }
static auto sample(Id id, Tick t, Tick seq=2) -> Captured {
    return {id,seq,t,t+ms,t+3*ms,{.32,1.12,-.28},{0.,0.,.6,.8},{0.,1.60,0.}};
}
int main() {
    const auto mapped=Rigid{{4.,0.,1.},{0.,0.,1.,0.}};
    const auto ref=digest(4);
    for(const auto hand:{Hand::Left,Hand::Right}) {
        const Id id{hand,1,13,16,19,ref,digest(121)};
        const Tick t=1000*ms;
        Gate g{hand,ref,mapped};
        auto f=sample(id,t+8*ms);
        C(!g.offer(f,t+20*ms));
        C(!g.arm({Id{hand,1,13,16,19,digest(3),digest(121)},t},t+ms));
        C(g.arm({id,t},t+ms));
        C(!g.view(t+8*ms));
        C(g.offer(f,t+20*ms));
        auto p=g.view(t+20*ms);
        C(p && p->captured==f.start && p->sequence==2);
        C(std::abs(p->writer[0]-3.68)<1e-10);
        C(std::abs(p->writer[1]+1.12)<1e-10);
        C(std::abs(p->writer[2]-.72)<1e-10);
        C(std::abs(p->q[2]-.8)<1e-10 && std::abs(p->q[3]+.6)<1e-10);
        C(g.view(f.start+50*ms-1)); C(!g.view(f.start+50*ms));
        C(!g.offer(f,t+21*ms)); C(!g.view(t+21*ms));
        g.stop(); C(!g.arm({id,t+30*ms},t+31*ms)); // consumed generation
        const Id next{hand,2,13,16,19,ref,digest(121)};
        C(g.arm({next,t+50*ms},t+51*ms));
        auto old=sample(next,t+48*ms);
        C(!g.offer(old,t+55*ms));
        C(!g.view(t+55*ms));
        for(unsigned i=3;i<22;++i) {
            const Id fresh{hand,i,13,16,19,ref,digest(121)};
            const auto time=t+100*ms*i;
            C(g.arm({fresh,time},time));
            auto bad=sample(fresh,time+ms);
            switch(i%7) {
                case 0: bad.ref[0]=1e12;break;
                case 1: bad.q={0,0,0,0};break;
                case 2: bad.end=bad.start+7*ms;break;
                case 3: bad.published=bad.start-1;break;
                case 4: ++bad.id.universe;break;
                case 5: bad.ref=bad.head;break;
                case 6: bad.id.reference=digest(8);break;
            }
            C(!g.offer(bad,time+12*ms));
            C(!g.view(time+12*ms));
        }
        auto no_binding=id;
        no_binding.capture_binding.fill(0);
        Gate binding{hand,ref,mapped};
        C(!binding.arm({no_binding,t},t));
        C(binding.arm({id,t},t));
        auto swapped=sample(id,t+8*ms);
        swapped.id.capture_binding[0]^=1;
        C(!binding.offer(swapped,t+20*ms));
        C(!binding.view(t+20*ms));
        Gate no_map{hand,ref,{}};
        C(!no_map.arm({id,t},t));
        Gate no_ref{hand,{},mapped};
        C(!no_ref.arm({id,t},t));
    }
    std::printf("PASS optical reference gate assertions=%u\n",assertions);
}
