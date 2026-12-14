#![forbid(unsafe_code)]
#![allow(dead_code)]
mod vr_source {
    use std::time::Instant;
    #[derive(Clone, Copy)]
    pub(crate) struct Pose {
        pub at:Instant,pub head:[f64;3],pub hand:[f64;3],pub right:[f64;3],
        pub up:[f64;3],pub forward:[f64;3],pub epoch:u64,
    }
}
mod watch { pub mod arm_api {
    use std::time::Instant;
    #[derive(Clone,Copy)]
    pub(crate) struct Pair {
        pub session:u64,pub stream:u64,pub sequence:u64,pub received:Instant,
        pub tick:u64,pub utc_ms:u64,pub gyro_tick:u64,pub gyro_utc_ms:u64,
        pub batch_index:u16,pub batch_count:u16,pub acc:[i16;3],pub gyro:[i16;3],
    }
}}
#[path="../../src/elbow.rs"] mod elbow;
