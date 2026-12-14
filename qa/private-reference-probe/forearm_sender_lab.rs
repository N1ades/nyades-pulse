#![allow(dead_code)]
#[path="../../src/forearm_space.rs"] mod forearm_space;
#[path="../../src/forearm_witness.rs"] mod forearm_witness;
#[path="../../src/forearm_output.rs"] mod forearm_output;
fn main(){ if !forearm_output::offline_sender_lab(){std::process::exit(2);} }
