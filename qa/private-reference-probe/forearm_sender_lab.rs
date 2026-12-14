#![allow(dead_code)]
// The actual modules below see only data shapes; this harness cannot load SteamVR or BLE.
mod vr_source {
    #[derive(Debug,Clone,Copy)]
    pub(crate) struct Pose {
        pub at:std::time::Instant,pub head:[f64;3],pub hand:[f64;3],
        pub right:[f64;3],pub up:[f64;3],pub forward:[f64;3],pub epoch:u64,
    }
}
mod watch { pub mod arm_api {
    #[derive(Clone,Copy,PartialEq,Eq)]
    pub struct Pair {
        pub session:u64,pub stream:u64,pub sequence:u64,pub received:std::time::Instant,
        pub tick:u64,pub utc_ms:u64,pub gyro_tick:u64,pub gyro_utc_ms:u64,
        pub batch_index:u16,pub batch_count:u16,pub acc:[i16;3],pub gyro:[i16;3],
    }
}}
#[path="../../src/elbow.rs"] mod elbow;
#[path="../../src/forearm_tracking.rs"] mod forearm_tracking;
#[path="forearm_motion_lab.rs"] mod forearm_motion_lab;
#[path="../../src/forearm_space.rs"] mod forearm_space;
#[path="../../src/forearm_witness.rs"] mod forearm_witness;
#[path="../../src/forearm_output.rs"] mod forearm_output;
fn main(){ if !forearm_output::offline_sender_lab(){std::process::exit(2);} }
