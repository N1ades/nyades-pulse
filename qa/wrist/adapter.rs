#![allow(dead_code)]
pub mod vr_source {
    #[derive(Clone,Copy)] pub struct Pose {pub at:std::time::Instant,pub head:[f64;3],pub hand:[f64;3],pub right:[f64;3],pub up:[f64;3],pub forward:[f64;3],pub epoch:u64}
}
pub mod elbow {
    #[derive(Clone,Copy)]pub struct Preview {pub shoulder:[f64;3],pub hand:[f64;3],pub right:[f64;3],pub estimate:[f64;3],pub hypotheses:Option<()>,pub accepted:usize,pub tilt:Option<f64>}
    pub mod temporal{
        use super::Preview;use crate::vr_source::Pose;use std::time::Instant;
        #[derive(Clone,Copy,PartialEq,Eq)]pub enum SceneStatus{Range,Identified}
        #[derive(Clone,Copy)]pub enum ViewState{Constrained}
        #[derive(Clone,Copy)]pub struct View{pub state:ViewState,pub point:Option<[f64;3]>,pub shoulder:Option<[f64;3]>,pub choices:[[f64;3];8],pub n:u8,pub spread_m:Option<f64>,pub oldest:Option<Instant>}
        #[derive(Clone,Copy)]pub struct Diagnostic{pub side:bool,pub epoch:u64,pub pose:Option<Pose>,pub waist:Option<()>,pub d3_at:Option<Instant>,pub views:[View;3]}
        pub struct Frame{pub baseline:Option<Preview>,pub torso:Option<Preview>,pub hybrid:Option<Preview>,pub status:SceneStatus,pub diagnostic:Diagnostic}
        impl Frame{pub fn oldest(&self)->Option<Instant>{self.diagnostic.views[2].oldest}}
    }
}
#[path="../../src/forearm_tracking.rs"]mod forearm_tracking;
