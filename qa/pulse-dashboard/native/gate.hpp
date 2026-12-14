#pragma once
namespace ny {
// One existing user session only. Never invoke an overlay launcher or persist a service.
template<class Env>int oneSession(Env& env,bool wait){
    while(!env.stopped() && !env.lookup()){
        if(!wait)return 20;
        env.idle(1000);
    }
    for(unsigned attempt=0;attempt<80;attempt++){
        if(env.stopped())return 0;
        if(!env.alive())return 20;
        int code=env.connect();
        if(code==0)return env.run();
        if(code!=21 || !wait)return code;
        env.idle(350);
    }
    return 21;
}
}
