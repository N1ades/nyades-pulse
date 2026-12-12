use super::*;
fn packet(sid: u8, cid: u8, t: Tlv) -> Packet {
    Packet::new(sid, cid, &t.serialize())
}
fn response(s: u8, c: u8) -> Tlv {
    match (s, c) {
        (1, 7) => Tlv::new().str(7, "test").u8(31, 0),
        (1, 2) => Tlv::new().add(
            1,
            D3_SERVICES[1..]
                .iter()
                .map(|s| u8::from(*s == 26))
                .collect::<Vec<u8>>(),
        ),
        (1, 3) => {
            let mut rows = Tlv::new();
            for sid in [1, 26] {
                let v: Vec<u8> = commands_for(sid)
                    .unwrap()
                    .iter()
                    .map(|c| u8::from(matches!((sid, *c), (1, 49 | 55) | (26, 5 | 6))))
                    .collect();
                rows = rows.u8(2, sid).add(4, v)
            }
            Tlv::new().sub(0x81, &rows)
        }
        (26, 5) => Tlv::new().u8(2, 0),
        _ => Tlv::new().u8(127, 0),
    }
}
const TRACE: &[(u8, u8)] = &[(1, 7), (1, 5), (1, 2), (1, 3), (1, 55), (26, 5), (1, 49)];

#[test]
fn d3_accepts_only_the_matching_plain_clock_echo_during_encrypted_setup() {
    let key = [0x42; 32];
    let clock = crate::proto::build_time_sync(1_800_000_000, 10_800);
    let echo = Tlv::new()
        .u32(0x7f, 100_000)
        .u32(1, 1_800_000_000)
        .add(2, [3, 0]);
    let setup = |clock_reply: &Tlv, plain: (u8, u8)| {
        post_auth(
            |s, c, request| {
                let reply = if (s, c) == plain {
                    packet(
                        s,
                        c,
                        if plain == (1, 5) {
                            clock_reply.clone()
                        } else {
                            response(s, c)
                        },
                    )
                } else {
                    let body = crate::proto::encrypt_body(&response(s, c).serialize(), &key, true)?;
                    Packet::new(s, c, &body)
                };
                verified_reply(reply, Some(&key), true, Some(request))
            },
            || "000001".into(),
            &clock,
        )
    };
    assert!(setup(&echo, (0, 0)).is_ok());
    assert!(setup(&echo, (1, 5)).is_ok());
    for &stage in TRACE.iter().filter(|&&stage| stage != (1, 5)) {
        assert!(setup(&echo, stage).is_err(), "{stage:?}");
    }
    for invalid in [
        clock.clone(),
        clock.clone().u32(0x7f, 100_001),
        Tlv::new().u32(0x7f, 100_000),
        Tlv::new()
            .u32(0x7f, 100_000)
            .u32(1, 1_799_999_999)
            .add(2, [3, 0]),
        Tlv::new()
            .u32(0x7f, 100_000)
            .u32(1, 1_800_000_000)
            .add(2, [2, 0]),
        echo.clone().u32(1, 1_800_000_000),
        echo.clone().u8(0x7c, 1),
        echo.clone().empty(0x7d),
    ] {
        assert!(setup(&invalid, (1, 5)).is_err(), "{invalid:?}");
    }
}

fn run(stage: (u8, u8), bad: Tlv, id: &str) -> (bool, Vec<(u8, u8)>) {
    let mut trace = vec![];
    let result = post_auth(
        |s, c, body| {
            trace.push((s, c));
            assert!(may_send(s, c, true));
            if (s, c) == (26, 5) {
                assert_eq!(body.get_str(1), id);
            }
            Ok(packet(
                s,
                c,
                if (s, c) == stage {
                    bad.clone()
                } else {
                    response(s, c)
                },
            ))
        },
        || id.into(),
        &Tlv::new().u32(1, 111),
    );
    (result.is_ok(), trace)
}

#[test]
fn post_auth_sequence_enforces_all_mandatory_stages() {
    let (ok, trace) = run((0, 0), Tlv::new(), "000001");
    assert!(ok);
    assert_eq!(trace, TRACE);
    for &(s, c) in TRACE {
        for t in [
            Tlv::new(),
            Tlv::new().u8(127, 66),
            Tlv::new().empty(127),
            Tlv::new().u8(127, 0).u8(127, 0),
        ] {
            let (ok, calls) = run((s, c), t, "000001");
            assert!(!ok && calls.last() == Some(&(s, c)));
        }
    }
    for t in [
        Tlv::new().u8(2, 1),
        Tlv::new().u8(2, 2),
        Tlv::new().empty(2),
        Tlv::new().u8(127, 0),
        Tlv::new().u8(2, 0).u8(2, 0),
    ] {
        let (ok, calls) = run((26, 5), t, "000001");
        assert!(!ok && calls.last() == Some(&(26, 5)));
    }
    for id in ["", "1234", "000 000", "123456789012345678901234567890123"] {
        let (ok, calls) = run((0, 0), Tlv::new(), id);
        assert!(!ok && !calls.contains(&(26, 5)));
    }
    for field in [
        Tlv::new().u8(31, 1),
        Tlv::new().u8(31, 2),
        Tlv::new().u8(31, 0).u8(31, 0),
    ] {
        let (ok, calls) = run((1, 7), field.str(7, "test"), "000001");
        assert!(!ok && calls == [(1, 7)]);
    }
}
#[test]
fn setup_status_needs_success_or_a_requested_value() {
    assert!(!run((1, 49), Tlv::new().u8(85, 1), "000001").0);
    assert!(!run((1, 49), Tlv::new().empty(1), "000001").0);
    assert!(run((1, 49), Tlv::new().u8(6, 0), "000001").0);
    for id in ["", "123456x", " 123456", "00000"] {
        assert!(validated_account(id).is_err());
    }
}
#[test]
fn empty_or_incomplete_capabilities_do_not_count_as_verified() {
    for s in [2, 3] {
        let (ok, calls) = run((1, s), Tlv::new().u8(127, 0), "000001");
        assert!(!ok && calls.last() == Some(&(1, s)));
    }
}
#[test]
fn retry_and_pair_are_strictly_watch_selected() {
    let resume = Tlv::new().u8(1, 4).u8(2, 2);
    let retry = resume.clone().u8(14, 3);
    let mut i = 0;
    let route = select_route(|| {
        i += 1;
        Ok(packet(
            1,
            51,
            if i == 1 {
                retry.clone()
            } else {
                resume.clone()
            },
        ))
    })
    .unwrap();
    assert_eq!((i, route), (2, Route::Reconnect));
    i = 0;
    assert!(
        select_route(|| {
            i += 1;
            Ok(packet(1, 51, retry.clone()))
        })
        .is_err()
    );
    assert_eq!(i, 2);
    for invalid in [
        resume.clone().u8(14, 2),
        resume.clone().u8(1, 4),
        resume.clone().u8(2, 1),
        resume.clone().u8(127, 1),
        resume.u8(14, 1).u8(14, 1),
    ] {
        assert!(select_route(|| Ok(packet(1, 51, invalid.clone()))).is_err());
    }
    for explicit in [false, true] {
        assert!(authorize(route, None, explicit).is_err());
        assert_eq!(
            authorize(route, Some(vec![0]), explicit),
            Ok(Auth::Resume(vec![0]))
        );
        assert_eq!(
            authorize(Route::FirstPair, None, explicit).is_ok(),
            explicit
        );
        assert_eq!(
            authorize(Route::FirstPair, Some(vec![0]), explicit).is_ok(),
            explicit
        );
        for (s, c) in [(1, 48), (1, 62), (26, 6)] {
            assert!(!may_send(s, c, explicit));
        }
    }
    assert!(!may_send(26, 5, false));
}
