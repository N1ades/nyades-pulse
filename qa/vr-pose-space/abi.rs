//! C-to-Rust proof built only from the pinned SDK and two fake modules.
#![allow(dead_code)]
#[cfg(not(all(test, windows, target_arch = "x86_64")))]
compile_error!("Compile the fake harness with --test for x64 Windows");
#[path = "../../src/vr_source.rs"]
mod vr_source;

use std::{ffi::c_void, sync::Mutex, time::Instant};
use vr_source::{Fault, SimAbi};
static SERIAL: Mutex<()> = Mutex::new(());

unsafe extern "C" {
    fn raw_space_reset(mode:u32);
    fn raw_space_table()->*const c_void;
    fn raw_space_call_count(i:u32)->u32;
}

fn with_fake<R>(mode:u32, f:impl FnOnce(&mut SimAbi)->R)->R {
    let _locked=SERIAL.lock().unwrap();
    // SAFETY: this test owns C fake state; all its functions and table are stationary.
    unsafe { raw_space_reset(mode); }
    let mut system=unsafe { SimAbi::new(raw_space_table()) }.unwrap();
    let result=f(&mut system);
    assert_eq!(unsafe {raw_space_call_count(99)},0);
    result
}

fn clock()->impl FnMut()->Option<u64> {
    let mut at=1_000_000_000;
    move||{at+=100_000;Some(at)}
}

#[test]
fn official_c_aggregate_and_enum_slots_match_rust_both_hands() {
    for left in [true,false] {
        with_fake(0, |system| {
            let at=Instant::now();
            let (standing,space)=system.latest_with_space(left,at,clock()).unwrap();
            let w=space.unwrap();
            let id=w.binding();
            assert_eq!(id.universe,91);
            assert_eq!(id.optical_epoch,standing.epoch);
            assert_eq!(id.left,left);
            let expected=if left {[-0.5,1.1,-0.2]} else {[0.35,1.21,-0.55]};
            let (xyz,q)=w.to_raw(id,w.read_window_qpc_ns().1,standing.hand,[0.5,0.5,0.5,0.5]).unwrap();
            assert!(xyz.into_iter().zip(expected).all(|(a,b)|(a-b).abs()<2e-6));
            let s=0.5_f64.sqrt();
            assert!(q.into_iter().zip([s,0.,0.,s]).all(|(a,b)|(a-b).abs()<2e-6));
            for (slot,expected) in [1,1,2,2].into_iter().enumerate() {
                assert_eq!(unsafe{raw_space_call_count(slot as u32)},expected);
            }
        });
    }
}
#[test]
fn official_c_universe_basis_and_reset_races_drop_the_witness() {
    for mode in [1,2,3,4,5] {
        with_fake(mode, |system| {
            let r=system.latest_with_space(true,Instant::now(),clock());
            if mode==4 {assert_eq!(r.err(),Some(Fault::Changed));}
            else {assert!(r.unwrap().1.is_none(),"unexpected witness in mode {mode}");}
        });
    }
}
#[test]
fn existing_standing_only_path_never_queries_raw_or_properties() {
    with_fake(0, |system| {
        assert!(system.latest(true,Instant::now()).is_ok());
        assert_eq!(unsafe{raw_space_call_count(0)},0);
        assert_eq!(unsafe{raw_space_call_count(1)},1);
        assert_eq!(unsafe{raw_space_call_count(2)},0);
        assert_eq!(unsafe{raw_space_call_count(3)},0);
    });
}

