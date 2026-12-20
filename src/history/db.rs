//! One SQLite connection, owned entirely by the history worker.
//! Ranges use the watch timestamp only when its semantics are known.
use super::{Batch, Cursor, Metric, Page, Query, Row, Source};
use rusqlite::{Connection, Error, ErrorCode, OpenFlags, TransactionBehavior, params};
use std::path::Path;
use std::time::Duration;

const APP_ID: i64 = 0x4e505548; // NPUH
const ARCHIVE_WINDOW_MS: i64 = 86_400_000;

const SCHEMA: &str = "
    CREATE TABLE history_meta (
        id INTEGER PRIMARY KEY CHECK(id=1),
        salt BLOB NOT NULL CHECK(length(salt)=16)
    ) STRICT;
    INSERT INTO history_meta VALUES (1,randomblob(16));
    CREATE TABLE observation (
        id INTEGER PRIMARY KEY,
        device BLOB NOT NULL CHECK(length(device)=16),
        received_ms INTEGER NOT NULL CHECK(received_ms>=0),
        measured_ms INTEGER CHECK(measured_ms>=0),
        stamp_ms INTEGER GENERATED ALWAYS AS (coalesce(measured_ms,received_ms)) VIRTUAL,
        metric INTEGER NOT NULL CHECK(metric BETWEEN 1 AND 10),
        value INTEGER NOT NULL CHECK(value >= 0),
        source INTEGER NOT NULL,
        quality INTEGER CHECK(quality BETWEEN 0 AND 255),
        archive_key BLOB CHECK(archive_key IS NULL OR length(archive_key)=16)
    ) STRICT;
    CREATE INDEX history_time ON observation(stamp_ms DESC,id DESC);
    CREATE INDEX history_metric ON observation(metric,stamp_ms DESC,id DESC);
    CREATE INDEX history_archive ON observation(device,archive_key,metric,received_ms)
        WHERE archive_key IS NOT NULL;
    PRAGMA application_id=0x4e505548;
    PRAGMA user_version=1;
";

// Only repeated indexed archive reads use this check. Equal live values and
// identical daily snapshots are distinct observations. Do not expire records.
const INSERT: &str = "
    INSERT INTO observation(device,received_ms,measured_ms,metric,value,source,quality,archive_key)
    SELECT ?1,?2,?3,?4,?5,?6,?7,?8
    WHERE ?8 IS NULL OR NOT EXISTS (
        SELECT 1 FROM observation WHERE device=?1 AND archive_key=?8 AND metric=?4
        AND (?3 IS NOT NULL OR (received_ms>=?9 AND received_ms<=?2))
    )";

pub(super) struct Store {
    conn: Connection,
    salt: Vec<u8>,
}

fn error(e: Error) -> String {
    use ErrorCode::*;
    let message = match e.sqlite_error_code() {
        Some(DatabaseBusy | DatabaseLocked) => "History is locked. Close other copies of Pulse.",
        Some(DiskFull) => "The history disk is full. Free some space.",
        Some(ReadOnly | PermissionDenied | CannotOpen) => "Pulse cannot open history for writing.",
        Some(DatabaseCorrupt | NotADatabase) => "History is damaged. The file was not replaced.",
        Some(SystemIoFailure) => "History storage is unavailable. Check the disk.",
        _ => "Could not read or write local history.",
    };
    // Never print the statement, rows or local account path.
    if let Error::SqliteFailure(code, _) = e {
        format!("{message} (SQLite {})", code.extended_code)
    } else {
        message.to_owned()
    }
}

fn local_directory(path: &Path) -> Result<(), String> {
    use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
    use std::path::{Component, Prefix};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let failure = "History needs a local, writable folder.";
    let Some(parent) = path.parent() else {
        return Err(failure.into());
    };
    let Some(Component::Prefix(prefix)) = parent.components().next() else {
        return Err(failure.into());
    };
    if !matches!(prefix.kind(), Prefix::Disk(_)) || !parent.is_absolute() {
        return Err(failure.into());
    }
    let root: Vec<u16> = prefix.as_os_str().encode_wide().chain([92, 0]).collect();
    // SAFETY: root is a NUL-terminated drive root, for example C:\.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
        return Err(failure.into());
    }
    for p in path.ancestors() {
        match p.symlink_metadata() {
            Ok(m) if m.file_attributes() & 0x400 != 0 => return Err(failure.into()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failure.into()),
            _ => {}
        }
    }
    std::fs::create_dir_all(parent).map_err(|_| failure.to_owned())
}

impl Store {
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        local_directory(path)?;
        // Do not interpret the path as a URI. Do not load SQLite extensions.
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut conn = Connection::open_with_flags(path, flags).map_err(error)?;
        conn.busy_timeout(Duration::from_millis(300))
            .map_err(error)?;
        conn.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;
            PRAGMA synchronous=FULL;",
        )
        .map_err(error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let app: i64 = tx
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .map_err(error)?;
        let version: i64 = tx
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(error)?;
        if app == 0 && version == 0 {
            let empty: bool = tx
                .query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
                    r.get(0)
                })
                .map_err(error)?;
            if !empty {
                return Err("Not a Pulse history database. File kept unchanged.".into());
            }
            tx.execute_batch(SCHEMA).map_err(error)?;
        } else if app != APP_ID || version != 1 {
            return Err("Unsupported history format. File kept unchanged.".into());
        }
        let salt: Vec<u8> = tx
            .query_row("SELECT salt FROM history_meta WHERE id=1", [], |r| r.get(0))
            .map_err(error)?;
        if salt.len() != 16 {
            return Err("History metadata is damaged.".into());
        }
        tx.commit().map_err(error)?;
        Ok(Self { conn, salt })
    }

    pub(super) fn first_new_id(&self) -> Result<i64, String> {
        self.conn
            .query_row("SELECT COALESCE(MAX(id),0)+1 FROM observation", [], |r| {
                r.get(0)
            })
            .map_err(error)
    }

    pub(super) fn write(&mut self, batches: &[Batch]) -> Result<u64, String> {
        let local_digest = |data: &[u8]| -> Result<Vec<u8>, String> {
            let input = [self.salt.as_slice(), data].concat();
            crate::crypto::sha256(&input)
                .map(|d| d.into_iter().take(16).collect())
                .map_err(|_| "Cannot prepare local history identifiers.".to_owned())
        };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let mut count = 0;
        {
            let mut statement = tx.prepare_cached(INSERT).map_err(error)?;
            for batch in batches {
                let device =
                    local_digest(&batch.device.ok_or("Cannot identify the history source.")?)?;
                let start = batch.received_ms.saturating_sub(ARCHIVE_WINDOW_MS);
                for r in &batch.rows {
                    let key = r
                        .archive_key
                        .as_ref()
                        .map(|k| local_digest(k))
                        .transpose()?;
                    if r.source == Source::Archive && key.is_none() {
                        return Err("Could not verify a history record.".into());
                    }
                    count += statement
                        .execute(params![
                            device,
                            batch.received_ms,
                            r.measured_ms,
                            r.metric as i64,
                            r.value,
                            r.source as i64,
                            r.quality,
                            key,
                            start,
                        ])
                        .map_err(error)? as u64;
                }
            }
        }
        tx.commit().map_err(error)?;
        Ok(count)
    }

    pub(super) fn page(&self, query: &Query) -> Result<Page, String> {
        let limit = query.size.clamp(1, 200);
        let cursor = query.cursor.unwrap_or(Cursor {
            time_ms: i64::MAX,
            id: i64::MAX,
            newer: false,
        });
        let (op, order) = if cursor.newer {
            (">", "ASC")
        } else {
            ("<", "DESC")
        };
        // Choose one of four fixed query shapes. Both lookup orders have a
        // covering time index. A cursor never scans or skips N prior pages.
        let filter = if query.metric.is_some() {
            "metric=?6 AND"
        } else {
            ""
        };
        let sql = format!(
            "SELECT id,received_ms,measured_ms,metric,value,source,quality,device
            FROM observation WHERE {filter} stamp_ms>=?1 AND stamp_ms<?2
            AND (stamp_ms,id) {op} (?3,?4)
            ORDER BY stamp_ms {order},id {order} LIMIT ?5"
        );
        let mut values = vec![
            query.since_ms.unwrap_or(0),
            query.until_ms.unwrap_or(i64::MAX),
            cursor.time_ms,
            cursor.id,
            (limit + 1) as i64,
        ];
        if let Some(metric) = query.metric {
            values.push(metric as i64);
        }
        let mut stmt = self.conn.prepare_cached(&sql).map_err(error)?;
        let mut records = stmt
            .query(rusqlite::params_from_iter(values))
            .map_err(error)?;
        let mut rows = Vec::with_capacity(limit + 1);
        let mut groups = std::collections::HashMap::new();
        while let Some(r) = records.next().map_err(error)? {
            let metric_id: i64 = r.get(3).map_err(error)?;
            let metric = Metric::ALL
                .into_iter()
                .find(|m| *m as i64 == metric_id)
                .ok_or("Unknown history metric.")?;
            let source =
                Source::label(r.get(5).map_err(error)?).ok_or("Unknown history source.")?;
            let key: [u8; 16] = r.get(7).map_err(error)?;
            let next = groups.len() as u32 + 1;
            let link_group = *groups.entry(key).or_insert(next);
            rows.push(Row {
                link_group,
                id: r.get(0).map_err(error)?,
                received_ms: r.get(1).map_err(error)?,
                measured_ms: r.get(2).map_err(error)?,
                metric,
                value: r.get(4).map_err(error)?,
                source,
                quality: r.get(6).map_err(error)?,
            });
        }
        let extra = rows.len() > limit;
        rows.truncate(limit);
        if cursor.newer {
            rows.reverse();
        }
        let (has_older, has_newer) = if cursor.newer {
            (true, extra)
        } else {
            (extra, query.cursor.is_some())
        };
        let anchor = |r: &Row, newer: bool| Cursor {
            time_ms: r.measured_ms.unwrap_or(r.received_ms),
            id: r.id,
            newer,
        };
        let older = rows.last().filter(|_| has_older).map(|r| anchor(r, false));
        let newer = rows.first().filter(|_| has_newer).map(|r| anchor(r, true));
        Ok(Page { rows, older, newer })
    }

    pub(crate) fn export_csv(&self, out_path: &Path) -> Result<usize, String> {
        use std::fmt::Write as _;
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Could not create export folder: {e}"))?;
        }
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, received_ms, measured_ms, metric, value, source, quality
                 FROM observation ORDER BY stamp_ms DESC, id DESC LIMIT 100000",
            )
            .map_err(error)?;
        let mut csv = String::from("id,timestamp_ms,timestamp_kind,metric,value,unit,source,quality\n");
        let mut count = 0usize;
        let mut rows = stmt.query([]).map_err(error)?;
        while let Some(r) = rows.next().map_err(error)? {
            let id: i64 = r.get(0).map_err(error)?;
            let received_ms: i64 = r.get(1).map_err(error)?;
            let measured_ms: Option<i64> = r.get(2).map_err(error)?;
            let metric_id: i64 = r.get(3).map_err(error)?;
            let value: i64 = r.get(4).map_err(error)?;
            let src_id: i64 = r.get(5).map_err(error)?;
            let quality: Option<i64> = r.get(6).map_err(error)?;
            let metric = Metric::ALL
                .into_iter()
                .find(|m| *m as i64 == metric_id)
                .unwrap_or(Metric::ALL[0]);
            let source = Source::label(src_id).unwrap_or("Unknown");
            let (ts, kind) = match measured_ms {
                Some(m) => (m, "measured"),
                None => (received_ms, "received"),
            };
            let q = quality.map_or_else(String::new, |v| v.to_string());
            let _ = writeln!(
                csv,
                "{id},{ts},{kind},{},{value},{},\"{}\",{q}",
                metric.label(),
                metric.unit(),
                source.replace('"', "\"\"")
            );
            count += 1;
        }
        std::fs::write(out_path, csv).map_err(|e| format!("Could not write CSV: {e}"))?;
        Ok(count)
    }
}

pub(crate) fn export_history_csv(db_path: &Path, out_path: &Path) -> Result<usize, String> {
    let store = Store::open(db_path)?;
    store.export_csv(out_path)
}
