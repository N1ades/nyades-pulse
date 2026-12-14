//! Compile this crate only with rustc --test, never with a production loader.
#![allow(dead_code)]
#[cfg(not(all(test, windows, target_arch = "x86_64")))]
compile_error!("This harness must be built with --test for x64 Windows.");

#[path = "../../src/vr_source.rs"]
mod vr_source;

mod c_abi {
    use super::vr_source::{Fault, Pose, SimAbi};
    use std::{
        ffi::{CStr, c_char, c_void},
        ptr,
        sync::{Mutex, MutexGuard},
        time::{Duration, Instant},
    };

    unsafe extern "C" {
        fn abi_fake_reset(mode: u32);
        fn abi_fake_table() -> *const c_void;
        fn abi_fake_version() -> *const c_char;
        fn abi_fake_background() -> u32;
        fn abi_fake_event(kind: u32, device: u32);
        fn abi_fake_events(kind: u32, device: u32, count: u32);
        fn abi_fake_after_pose(kind: u32, device: u32);
        fn abi_fake_bitmap() -> u32;
        fn abi_fake_errors() -> u32;
        fn abi_fake_pose_calls() -> u32;
        fn abi_fake_poll_calls() -> u32;
        fn abi_fake_copy_guard() -> bool;
        fn abi_fake_selftest() -> i32;
    }

    // C static data never escapes the exclusive lifetime of this guard.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn fake(mode: u32) -> MutexGuard<'static, ()> {
        let lock = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { abi_fake_reset(mode) };
        lock
    }

    fn table() -> SimAbi {
        unsafe { SimAbi::new(abi_fake_table()) }.unwrap_or_else(|fault| panic!("{fault:?}"))
    }

    fn guard_intact() {
        unsafe {
            assert!(abi_fake_copy_guard(), "FnTable canary changed");
            assert_eq!(
                abi_fake_errors(),
                0,
                "fake caught invalid buffer/count/index"
            );
        }
    }

    fn check_pose(p: Pose, time: Instant, hand: [f64; 3], controller_up: [f64; 3]) {
        assert_eq!(p.at, time);
        assert_eq!(p.head, [1.25, 2.5, -4.75]);
        assert_eq!(p.hand, hand);
        assert_eq!(p.right, [0., 0., -1.], "headset local +X in world");
        assert_eq!(p.forward, [-1., 0., 0.], "headset local -Z in world");
        assert_eq!(p.up, controller_up, "controller local +Y in world");
        assert_ne!(p.epoch, 0);
    }

    #[test]
    fn version_slot_null_and_background_contract() {
        let _exclusive = fake(0);
        unsafe {
            assert_eq!(abi_fake_selftest(), 0);
            abi_fake_reset(0);
            assert_eq!(CStr::from_ptr(abi_fake_version()), c"FnTable:IVRSystem_026");
            assert_eq!(abi_fake_background(), 3);
            assert!(matches!(SimAbi::new(ptr::null()), Err(Fault::Failed)));
            assert!(matches!(
                SimAbi::new(abi_fake_table().cast::<u8>().wrapping_add(1).cast()),
                Err(Fault::Failed)
            ));
            assert!(matches!(
                SimAbi::new_versioned(abi_fake_table(), c"IVRSystem_025"),
                Err(Fault::Failed)
            ));
            assert!(SimAbi::new_versioned(abi_fake_table(), c"IVRSystem_026").is_ok());
            for mode in [1, 2] {
                abi_fake_reset(mode);
                assert!(matches!(SimAbi::new(abi_fake_table()), Err(Fault::Failed)));
                assert_eq!(abi_fake_bitmap(), 0);
            }
        }
        guard_intact();
        // The test backend contains no loader. Check the production ordinal and
        // uses as source literals rather than calling init to compare arguments.
        let source = include_str!("../../src/vr_source.rs");
        assert!(source.contains("VR_APPLICATION_BACKGROUND: i32 = 3"));
        assert!(source.contains("init(&mut error, VR_APPLICATION_BACKGROUND, std::ptr::null())"));
        assert!(source.contains("FnTable:IVRSystem_026"));
    }

    #[test]
    fn real_snapshot_preserves_markers_signed_columns_and_boundary_index() {
        let _exclusive = fake(0);
        let at = Instant::now();
        let mut left = table();
        let p = left.latest(true, at).unwrap();
        check_pose(p, at, [3.25, 4.5, -5.75], [1., 0., 0.]);
        let again = at + Duration::from_millis(16);
        assert_eq!(left.latest(true, again).unwrap().epoch, p.epoch);
        let mut right = table();
        check_pose(
            right.latest(false, at).unwrap(),
            at,
            [-6.25, 7.5, 8.75],
            [0., 0., 1.],
        );
        unsafe {
            assert_eq!(abi_fake_bitmap(), 63, "one slot was not exercised");
            assert_eq!(abi_fake_pose_calls(), 3);
            assert_eq!(abi_fake_poll_calls(), 6, "drain before and after each pose");
        }
        guard_intact();
    }

    #[test]
    fn invalid_head_role_index_or_pose_never_yields_a_snapshot() {
        let _exclusive = fake(0);
        for mode in 3..=13 {
            unsafe { abi_fake_reset(mode) };
            let expected = if mode <= 4 { Fault::Head } else { Fault::Hand };
            assert_eq!(
                table().latest(true, Instant::now()).unwrap_err(),
                expected,
                "fixture mode {mode}"
            );
            guard_intact();
        }
    }

    #[test]
    fn first_snapshot_never_survives_midread_deactivation() {
        let _exclusive = fake(0);
        for index in [0, 11] {
            unsafe {
                abi_fake_reset(0);
                abi_fake_after_pose(101, index);
            }
            let result = table().latest(true, Instant::now());
            assert_eq!(
                result.err(),
                Some(Fault::Changed),
                "a lifecycle event during the first pose leaked a snapshot, index {index}"
            );
            guard_intact();
        }
    }

    #[test]
    fn event_budget_origin_and_binding_fail_closed_without_an_outbound_call() {
        let _exclusive = fake(0);
        let at = Instant::now();
        for kind in [700, 704, 705, 800, 808] {
            unsafe {
                abi_fake_reset(0);
                abi_fake_event(kind, u32::MAX);
            }
            assert_eq!(table().latest(true, at).unwrap_err(), Fault::Changed);
            assert_eq!(
                unsafe { abi_fake_pose_calls() },
                0,
                "called pose after event {kind}"
            );
            guard_intact();
        }
        unsafe {
            abi_fake_reset(0);
            abi_fake_events(101, 59, 33);
        }
        assert_eq!(table().latest(true, at).unwrap_err(), Fault::Stale);
        assert_eq!(
            unsafe { abi_fake_pose_calls() },
            0,
            "called pose with queued events"
        );
        assert_eq!(unsafe { abi_fake_poll_calls() }, 32);
        guard_intact();

        unsafe { abi_fake_reset(0) };
        let mut bound = table();
        assert!(bound.latest(true, at).is_ok());
        unsafe { abi_fake_event(101, 59) };
        assert!(
            bound.latest(true, at).is_ok(),
            "unrelated tracker invalidated HMD+hands"
        );
        unsafe { abi_fake_event(108, 11) };
        assert_eq!(bound.latest(true, at).unwrap_err(), Fault::Changed);
        guard_intact();
    }
}
