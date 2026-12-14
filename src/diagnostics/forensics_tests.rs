#[test]
fn wrist_trace_is_replayable_and_bounded() {
    let samples = [[i16::MIN, 804, i16::MAX]; 64];
    let row = super::forensics::batch(7, 8, 0, 9, 10, &samples).unwrap();
    let value: serde_json::Value = serde_json::from_str(&row).unwrap();
    assert_eq!(value["kind"], "d3_batch");
    assert_eq!(value["link_generation"], 7);
    assert_eq!(value["sensor"], "acc");
    assert_eq!(value["samples"][63], serde_json::json!([-32768, 804, 32767]));
    assert_eq!(row.lines().count(), 1);
    assert!(super::forensics::batch(7, 8, 0, 9, 10, &[[0,0,0]; 65]).is_none());
    assert!(super::forensics::batch(7, 8, 2, 9, 10, &samples).is_none());
}

#[cfg(feature = "vr-diagnostic-capture")]
#[test]
fn same_session_can_replay_rows_from_both_channels_after_writer_stops() {
    use super::*;
    let root = std::env::temp_dir().join(format!("pulse-replay-proof-{}-{}",std::process::id(),utc().unwrap()));
    fs::create_dir(&root).unwrap();
    let (writer, reader) = mpsc::sync_channel(QUEUE);
    let stats = Stats::default();
    let app = Application { subsystem: Subsystem::App, operation: Operation::Startup,
        outcome: Outcome::Started, elapsed_ms: 0, level: "INFO" };
    queue(&writer, &stats, Item::Application(app), true);
    let row = forensics::batch(88, 14, 1, 21, 100000, &[[1,-2,3]]).unwrap();
    queue(&writer, &stats, Item::Replay(row), false);
    let (reply, result) = mpsc::sync_channel(1);
    queue(&writer, &stats, Item::Flush(reply), true);
    drop(writer);
    run(reader, &stats, Sink::new(root.clone(), MAX_FILE), vec![]);
    assert_eq!(result.try_recv(), Ok(true));
    let decode = |name| -> serde_json::Value { serde_json::from_str(&fs::read_to_string(root.join(name)).unwrap()).unwrap() };
    let app = decode(FILE);
    let sensor = decode(REPLAY_FILES[0]);
    assert_eq!(app["session"], sensor["session"]);
    assert!(app["session_us"].as_u64() <= sensor["session_us"].as_u64());
    assert_eq!(sensor["samples"][0], serde_json::json!([1,-2,3]));
    assert_eq!(sensor["sensor"], "gyro");
}
