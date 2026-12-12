use super::{db::Store, *};
use crate::proto::Tlv;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Result<Self, String> {
        static N: AtomicU64 = AtomicU64::new(0);
        let id = N.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("pulse-history-test-{}-{id}", std::process::id()));
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        Ok(Self(dir.join("test.sqlite3")))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

fn query(metric: Option<Metric>, cursor: Option<Cursor>, size: usize) -> Query {
    Query {
        metric,
        cursor,
        since_ms: None,
        until_ms: None,
        size,
        reply: mpsc::channel().0,
    }
}

#[test]
fn archive_keeps_all_rows_and_deduplicates_only_repeated_reads() -> Result<(), String> {
    let path = Fixture::new()?;
    let item = Tlv::new().add(6, [0x80, 3, 98, 60]);
    let data = Tlv::new().sub(0x81, &Tlv::new().sub(0x84, &item).sub(0x84, &item));
    let mut store = Store::open(&path.0)?;
    let (a, last) = Batch::archive("synthetic-one", 0, &data);
    assert_eq!(last, (Some(98), Some(60)));
    let (b, _) = Batch::archive("synthetic-two", 0, &data);
    assert_eq!(store.write(&[a.clone(), a.clone(), b])?, 8);
    drop(store);
    let mut store = Store::open(&path.0)?;
    assert_eq!(store.write(&[a.clone()])?, 0);
    let mut later = a;
    later.received_ms += 86_400_001;
    assert_eq!(store.write(&[later])?, 4);
    let page = store.page(&query(Some(Metric::Spo2), None, 100))?;
    assert_eq!(page.rows.len(), 6);
    assert!(
        page.rows
            .iter()
            .all(|r| r.measured_ms.is_none() && r.display_value() == "98%")
    );
    let file = std::fs::read(&path.0).map_err(|e| e.to_string())?;
    assert!(!file.windows(9).any(|s| s == b"synthetic"));
    Ok(())
}

#[test]
fn metric_range_uses_source_time_and_ties_are_stable_across_pages() -> Result<(), String> {
    let fixture = Fixture::new()?;
    let mut db = Store::open(&fixture.0)?;
    let mut b = Batch::new("one");
    b.received_ms = 9_000;
    for n in 0..11 {
        b.push(Metric::Bpm, 80 + n, Source::Direct);
    }
    b.push(Metric::Battery, 0, Source::Battery);
    if let Some(item) = b.rows.first_mut() {
        item.measured_ms = Some(8_000);
    }
    assert_eq!(db.write(&[b])?, 12);
    let mut q = query(Some(Metric::Bpm), None, 4);
    q.since_ms = Some(9_000);
    q.until_ms = Some(9_001);
    let first = db.page(&q)?;
    assert!(first.newer.is_none() && first.older.is_some());
    q.cursor = first.older;
    let second = db.page(&q)?;
    q.cursor = second.older;
    let third = db.page(&q)?;
    assert!(third.older.is_none() && third.newer.is_some());
    let vals: Vec<_> = [&first, &second, &third]
        .into_iter()
        .flat_map(|p| p.rows.iter().map(|r| r.value))
        .collect();
    assert_eq!(vals, (81..=90).rev().collect::<Vec<_>>());
    q.cursor = third.newer;
    let again = db.page(&q)?;
    assert_eq!(again.rows.first().map(|r| r.value), Some(86));
    assert_eq!(again.older, second.older);
    q.cursor = None;
    q.since_ms = Some(8_000);
    q.until_ms = Some(9_000);
    let old = db.page(&q)?;
    assert_eq!(old.rows.len(), 1);
    assert_eq!(old.rows.first().and_then(|r| r.measured_ms), Some(8_000));
    Ok(())
}

#[test]
fn zeros_are_real_no_unknown_defaults_or_untrusted_states() {
    let data = Tlv::new().sub(
        0x81,
        &Tlv::new().sub(0x83, &Tlv::new().u32(5, 0).u32(7, 42)),
    );
    let (a, totals) = Batch::totals("abc", &data);
    assert_eq!(totals, [Some(0), None, Some(42)]);
    assert_eq!(a.rows.len(), 2);
    let state = Batch::power(
        "abc",
        br#"{"powerValue":0,"wearingStatus":"unknown","chargingStatus":"OFF"}"#,
    );
    assert_eq!(state.rows.len(), 2);
    assert!(state.rows.iter().all(|s| s.value == 0));
    assert!(
        Batch::power("abc", br#"{"powerValue":101}"#)
            .rows
            .is_empty()
    );
    assert!(Batch::power("abc", b"{}").rows.is_empty());
}

#[test]
fn recorder_flushes_on_exit_and_test_browser_never_opens_real_files() -> Result<(), String> {
    let fixture = Fixture::new()?;
    let recorder = Recorder::open(fixture.0.clone())?;
    let mut b = Batch::new("test");
    b.push(Metric::Bpm, 77, Source::Direct);
    for _ in 0..50 {
        recorder.record(b.clone());
    }
    let (reply, result) = mpsc::channel();
    (recorder.reader().send)(Query {
        reply,
        ..query(None, None, 12)
    })?;
    let page = result
        .recv_timeout(Duration::from_secs(5))
        .map_err(|e| e.to_string())??;
    assert_eq!(page.rows.len(), 12);
    recorder.record(b);
    recorder.shutdown();
    assert_eq!(
        Store::open(&fixture.0)?
            .page(&query(None, None, 100))?
            .rows
            .len(),
        51
    );
    let mut view = Browser::default();
    view.request(None, None, None, None, 12);
    assert!(
        view.poll()
            .is_some_and(|p| p.is_ok_and(|p| p.rows.is_empty()))
    );
    assert!(view.poll().is_none());
    assert!(!view.status().running);
    Ok(())
}

#[test]
fn acquisition_keeps_order_and_quality_without_inventing_times() -> Result<(), String> {
    let path = Fixture::new()?;
    let mut store = Store::open(&path.0)?;
    let (intervals, accepted) = Batch::intervals(
        "simulated",
        &[
            (950, Some(99)),
            (850, Some(11)),
            (720, None),
            (400, Some(60)),
            (9, Some(99)),
        ],
    );
    assert_eq!(accepted, vec![950, 400]);
    assert_eq!(store.write(&[intervals])?, 4);
    let page = store.page(&query(Some(Metric::Rr), None, 100))?;
    assert_eq!(
        page.rows
            .iter()
            .rev()
            .map(|r| (r.value, r.quality))
            .collect::<Vec<_>>(),
        vec![
            (950, Some(99)),
            (850, Some(11)),
            (720, None),
            (400, Some(60))
        ]
    );
    assert!(
        page.rows
            .iter()
            .all(|r| r.source == "Live RR" && r.measured_ms.is_none())
    );
    let data = Tlv::new().sub(
        0x81,
        &Tlv::new()
            .sub(0x82, &Tlv::new().u8(3, 92))
            .sub(0x82, &Tlv::new().u32(3, 65536 + 89))
            .sub(0x82, &Tlv::new().u8(3, 92)),
    );
    let direct = crate::proto::hr_readings(&data);
    assert_eq!(direct, [92, 92]);
    let mut passive = Batch::new("other");
    passive.push(Metric::Bpm, 92, Source::WithoutRequest);
    assert_eq!(store.write(&[Batch::direct("other", &direct), passive])?, 3);
    let bpm = store.page(&query(Some(Metric::Bpm), None, 100))?;
    assert_eq!(
        bpm.rows.iter().filter(|r| r.source == UNSOLICITED).count(),
        1
    );
    Ok(())
}

#[test]
fn failed_transaction_rolls_back_and_unknown_formats_are_not_replaced() -> Result<(), String> {
    let fixture = Fixture::new()?;
    let mut db = Store::open(&fixture.0)?;
    let good = Batch::direct("sample", &[71]);
    let mut invalid = good.clone();
    invalid.received_ms = -1;
    assert!(db.write(&[good.clone(), invalid]).is_err());
    assert!(db.page(&query(None, None, 5))?.rows.is_empty());
    assert_eq!(db.write(&[good])?, 1);
    drop(db);
    let conn = rusqlite::Connection::open(&fixture.0).map_err(|e| e.to_string())?;
    conn.execute_batch("PRAGMA user_version=9")
        .map_err(|e| e.to_string())?;
    drop(conn);
    assert!(Store::open(&fixture.0).is_err());
    let conn = rusqlite::Connection::open(&fixture.0).map_err(|e| e.to_string())?;
    let v: (i64, i64) = conn
        .query_row(
            "SELECT value,(SELECT user_version FROM pragma_user_version) FROM observation",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    assert_eq!(v, (71, 9));
    Ok(())
}

#[test]
fn busy_writer_retains_pending_batch_and_recovers_on_flush() -> Result<(), String> {
    let fixture = Fixture::new()?;
    let recorder = Recorder::open(fixture.0.clone())?;
    let request = || -> Reply {
        let (reply, result) = mpsc::channel();
        (recorder.reader().send)(Query {
            reply,
            ..query(None, None, 20)
        })?;
        result
            .recv_timeout(Duration::from_secs(5))
            .map_err(|e| e.to_string())?
    };
    assert!(request()?.rows.is_empty());
    let conn = rusqlite::Connection::open(&fixture.0).map_err(|e| e.to_string())?;
    conn.execute_batch("BEGIN IMMEDIATE")
        .map_err(|e| e.to_string())?;
    recorder.record(Batch::direct("watch", &[68, 69, 70]));
    assert!(request()?.rows.is_empty());
    let state = recorder
        .reader()
        .status
        .lock()
        .map_err(|_| "status")?
        .clone();
    assert!(
        state
            .error
            .is_some_and(|s| s.contains("locked") && s.contains("SQLite"))
    );
    assert_eq!((state.saved, state.pending, state.dropped), (0, 3, 0));
    conn.execute_batch("ROLLBACK").map_err(|e| e.to_string())?;
    drop(conn);
    recorder.shutdown();
    assert_eq!(
        Store::open(&fixture.0)?
            .page(&query(None, None, 100))?
            .rows
            .len(),
        3
    );
    Ok(())
}

#[test]
fn periodic_rows_are_separate_from_live_and_link_groups_are_page_local() -> Result<(), String> {
    let path = Fixture::new()?;
    let mut store = Store::open(&path.0)?;
    assert_eq!(store.first_new_id()?, 1);
    let mut a = Batch::new("one");
    a.push(Metric::Bpm, 72, Source::Periodic);
    let b = Batch::direct("two", &[72, 81]);
    assert_eq!(store.write(&[a, b])?, 3);
    drop(store);
    let mut db = Store::open(&path.0)?;
    assert_eq!(db.first_new_id()?, 4);
    let page = db.page(&query(Some(Metric::Bpm), None, 100))?;
    assert_eq!(page.rows.len(), 3);
    assert_eq!(page.rows[0].link_group, page.rows[1].link_group);
    assert_ne!(page.rows[1].link_group, page.rows[2].link_group);
    assert_eq!(page.rows[2].source, PERIODIC);
    assert!(page.rows[2].measured_ms.is_none());
    Ok(())
}
