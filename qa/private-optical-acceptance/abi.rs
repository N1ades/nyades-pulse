
//! Exercise the real read-only optical path on a fake official C FnTable.
#![allow(dead_code)]
#[path="../../src/vr_source.rs"] mod vr_source;
#[path="../../src/optical_acceptance.rs"] mod optical_acceptance;
use optical_acceptance::{Frame,FrameFault,Issue,Request,Side};
use std::{cell::Cell,ffi::c_void,sync::Mutex};
static SINGLE:Mutex<()>=Mutex::new(());
unsafe extern "C" {fn optical_fixture(m:u32)->*const c_void;fn optical_fixture_bad_calls()->u32;}

fn sample(mode:u32, span:u64)->Result<Frame,FrameFault>{
    let _guard=SINGLE.lock().unwrap();
    let system=unsafe{vr_source::SimAbi::new(optical_fixture(mode))}.unwrap();
    let tick=Cell::new(100_000_000);
    let r=Request{side:Side::Right,serial:"LHR-L".into(),local_motion:false};
    let frame=system.trial_reference(&r,||{
        let at=tick.get();tick.set(at+span);Some(at)
    });
    assert_eq!(unsafe{optical_fixture_bad_calls()},0);
    frame
}

#[test]
fn actual_steamvr_abi_path_observes_physical_but_does_not_assert_echo_pairing(){
    for (mode,label) in [(0,"EchoObservedNotPaired"),(1,"VirtualAbsent"),(2,"VirtualPresentInvalid")]{
        let f=sample(mode,90_000).unwrap();
        assert_eq!(f.universe,23);
        assert!(f.physical_reference.position_m.into_iter().zip([0.24,1.41,-0.27]).all(|(a,b)|(a-b).abs()<2e-6));
        let q=f.physical_reference.rotation_xyzw;
        assert!((q[3]-0.5_f64.sqrt()).abs()<2e-6 && (q[2]-0.5_f64.sqrt()).abs()<2e-6);
        assert_eq!(f.echo_status(),label);
    }
}
#[test]
fn refuse_a_label_switch_late_origin_or_long_read(){
    assert_eq!(sample(3,90_000).err(),Some(FrameFault::Identity(Issue::ReferenceIdentity)));
    assert_eq!(sample(4,90_000).err(),Some(FrameFault::Origin));
    assert_eq!(sample(5,90_000).err(),Some(FrameFault::Origin));
    assert_eq!(sample(0,6_000_001).err(),Some(FrameFault::Timing));
}
