#![allow(dead_code)]
pub mod optical_acceptance { #[derive(Clone,Copy)] pub struct Pose6 {pub position_m:[f64;3],pub rotation_xyzw:[f64;4]} }
#[path="../../src/forearm_space.rs"] mod forearm_space;
#[path="../../src/forearm_bootstrap.rs"] mod forearm_bootstrap;
