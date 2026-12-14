use super::*;
use std::cell::RefCell;
use std::rc::Rc;
#[derive(Default)]
struct Calls {
    spawn: u32,
    close: u32,
    kill: u32,
    died: bool,
    refuse: bool,
}
struct Fake(Rc<RefCell<Calls>>);
impl ChildControl for Fake {
    fn exited(&mut self) -> bool {
        self.0.borrow().died
    }
    fn close_pipe(&mut self) {
        self.0.borrow_mut().close += 1;
    }
    fn kill_owned(&mut self) {
        self.0.borrow_mut().kill += 1;
    }
}
fn start(c: &Rc<RefCell<Calls>>) -> Option<Fake> {
    let mut calls = c.borrow_mut();
    calls.spawn += 1;
    if calls.refuse {
        return None;
    }
    calls.died = false;
    Some(Fake(c.clone()))
}
fn intent(serial: u64, enabled: bool) -> Intent {
    Intent { serial, enabled }
}
#[test]
fn no_launch_until_explicit_start_and_no_duplicate() {
    let data = Rc::new(RefCell::new(Calls::default()));
    let t = Instant::now();
    let mut s = Supervisor::default();
    let tick = |s: &mut Supervisor<Fake>, i| s.tick(t, i, || start(&data));
    assert_eq!(tick(&mut s, intent(0, false)), Phase::Off);
    assert_eq!(data.borrow().spawn, 0);
    assert_eq!(tick(&mut s, intent(1, true)), Phase::Enabled);
    assert_eq!(tick(&mut s, intent(1, true)), Phase::Enabled);
    assert_eq!(data.borrow().spawn, 1);
}
#[test]
fn stop_waits_for_child_exit_then_rapid_restart_owns_new_child() {
    let data = Rc::new(RefCell::new(Calls::default()));
    let t = Instant::now();
    let mut s = Supervisor::default();
    s.tick(t, intent(1, true), || start(&data));
    assert_eq!(s.tick(t, intent(2, false), || start(&data)), Phase::Closing);
    assert_eq!(s.tick(t, intent(3, true), || start(&data)), Phase::Closing);
    assert_eq!((data.borrow().spawn, data.borrow().close), (1, 1));
    data.borrow_mut().died = true;
    assert_eq!(s.tick(t, intent(3, true), || start(&data)), Phase::Enabled);
    assert_eq!(data.borrow().spawn, 2);
}
#[test]
fn nonresponsive_stop_has_one_owned_fallback_and_never_resurrects() {
    let data = Rc::new(RefCell::new(Calls::default()));
    let t = Instant::now();
    let mut s = Supervisor::default();
    s.tick(t, intent(1, true), || start(&data));
    s.tick(t, intent(2, false), || start(&data));
    for after in [10, 100, 2000, 3000, 4000] {
        s.tick(t + Duration::from_millis(after), intent(2, false), || {
            start(&data)
        });
    }
    assert_eq!(
        (data.borrow().spawn, data.borrow().close, data.borrow().kill),
        (1, 1, 1)
    );
    data.borrow_mut().died = true;
    assert_eq!(
        s.tick(t + Duration::from_secs(5), intent(2, false), || start(
            &data
        )),
        Phase::Off
    );
}
#[test]
fn refused_launch_and_unexpected_exit_need_another_explicit_request() {
    let data = Rc::new(RefCell::new(Calls {
        refuse: true,
        ..Default::default()
    }));
    let t = Instant::now();
    let mut s = Supervisor::default();
    for _ in 0..4 {
        assert_eq!(s.tick(t, intent(1, true), || start(&data)), Phase::Ended);
    }
    assert_eq!(data.borrow().spawn, 1);
    data.borrow_mut().refuse = false;
    assert_eq!(s.tick(t, intent(3, true), || start(&data)), Phase::Enabled);
    data.borrow_mut().died = true;
    assert_eq!(s.tick(t, intent(3, true), || start(&data)), Phase::Ended);
    assert_eq!(s.tick(t, intent(3, true), || start(&data)), Phase::Ended);
    assert_eq!(data.borrow().spawn, 2);
}
#[test]
fn skipped_off_on_transition_cannot_reuse_old_lease() {
    let data = Rc::new(RefCell::new(Calls::default()));
    let t = Instant::now();
    let mut s = Supervisor::default();
    assert_eq!(s.tick(t, intent(1, true), || start(&data)), Phase::Enabled);
    assert_eq!(s.tick(t, intent(3, true), || start(&data)), Phase::Closing);
    assert_eq!((data.borrow().spawn, data.borrow().close), (1, 1));
}
