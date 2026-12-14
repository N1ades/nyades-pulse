// Internal entrypoint linked into Nyades Pulse. Invoke in its hidden child,
// never in the app's normal UI process. This reads data and shows an overlay only.
#include "worker.h"
#include "proof.hpp"
extern "C" int PulseDashboardMain(unsigned action,unsigned parent_pid,std::uintptr_t inherited_input) noexcept {
    using namespace ny;
    try{
        if(action==5){
            if(parent_pid || inherited_input)return 64;
            return requestStop();
        }
        ChildLease gate;
        if(action==1 || action==2 || action==3){
            if(!gate.open(parent_pid,inherited_input))return 29;
            if(!gate.pulse())return action==3?29:0;
        }else if(action!=4 || parent_pid || inherited_input)return 64;
        if(!SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32))return 50;
        if(action==3)return selfTest();
        return runNative(true,action==4?nullptr:&gate,action==2);
    }catch(...){return 70;}
}
