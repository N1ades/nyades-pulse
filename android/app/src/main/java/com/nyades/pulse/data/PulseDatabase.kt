package com.nyades.pulse.data

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

data class HealthSampleRow(
    val tsMs: Long,
    val bpm: Int,
    val hrvMs: Float?,
    val spo2: Int?,
    val steps: Int?,
    val battery: Int?,
    val source: String,
)

data class ArchivePointRow(
    val epochSecs: Long,
    val bpm: Int?,
    val restHr: Int?,
    val spo2: Int?,
)

data class SleepStagePoint(
    val startSecs: Long,
    val endSecs: Long,
    /** 1=Light, 2=Deep, 3=REM, 4=Awake, 5=Nap */
    val stage: Int,
)

data class SleepSessionRow(
    val startSecs: Long,
    val endSecs: Long,
    val bedSecs: Long?,
    val wakeSecs: Long?,
    val score: Int?,
    val efficiency: Int?,
    val latencyMin: Int?,
    val deepMin: Int,
    val lightMin: Int,
    val remMin: Int,
    val awakeMin: Int,
    val napMin: Int,
    val totalSleepMin: Int,
    val avgHr: Int?,
    val minHr: Int?,
    val maxHr: Int?,
    val avgSpo2: Int?,
    val minSpo2: Int?,
    val maxSpo2: Int?,
    val avgHrv: Int?,
    val avgBreathRate: Int?,
    val rdi: Float?,
    val wakeCount: Int?,
    val turnoverCount: Int?,
    val stages: List<SleepStagePoint>,
)

data class BloodPressureRow(
    val id: Long = 0L,
    val tsMs: Long,
    val systolic: Int,
    val diastolic: Int,
    val pulse: Int?,
    val posture: String = "sitting", // sitting | lying | standing
    val location: String = "left_wrist", // left_wrist | right_wrist | left_upper_arm | right_upper_arm
    val irregularPulse: Boolean = false,
    val note: String = "",
    val source: String = "manual", // watch_d3 | manual | health_connect
)

data class StressRow(
    val startSecs: Long,
    val endSecs: Long,
    val score: Int,
    /** 1=Relaxed, 2=Normal, 3=Moderate, 4=High */
    val level: Int,
    val measureType: Int = 0,
)

data class SkinTempRow(
    val tsMs: Long,
    val tempC: Float,
    val source: String = "watch_d3",
)

data class GpsPointRow(
    val tsSecs: Long,
    val lat: Double,
    val lon: Double,
    val alt: Float? = null,
    val pause: Boolean = false,
)

data class WorkoutRow(
    val startSecs: Long,
    val endSecs: Long,
    val sportType: Int,
    val durationSecs: Int,
    val calories: Int,
    val distanceM: Int,
    val steps: Int,
    val avgHr: Int?,
    val maxHr: Int?,
    val gpsPoints: List<GpsPointRow> = emptyList(),
)

data class EcgRow(
    val startMs: Long,
    val endMs: Long,
    val durationSecs: Int,
    val avgHr: Int,
    val arrhythmiaType: Int,
    val arrhythmiaLabel: String,
    val userSymptoms: Int,
    val appVersion: String,
    val sampleRateHz: Int,
    val samples: List<Float>,
)

data class HrvRow(
    val tsMs: Long,
    val rmssdMs: Float,
)

data class EmotionRow(
    val tsMs: Long,
    val status: Int,
    val valence: Int?,
    val arousal: Int?,
)

data class ApneaRow(
    val tsMs: Long,
    val level: Int,
)

data class DailyTotalRow(
    val dayYmd: String,
    val steps: Int,
    val calories: Int,
    val distanceM: Int,
    val updatedMs: Long,
)

class PulseDatabase(private val appContext: Context) :
    SQLiteOpenHelper(appContext, "nyades_pulse.db", null, 3) {

    override fun onCreate(db: SQLiteDatabase) {
        createV1Tables(db)
        createV2Tables(db)
        createV3Tables(db)
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        if (oldVersion < 2) {
            createV2Tables(db)
        }
        if (oldVersion < 3) {
            createV3Tables(db)
        }
    }

    private fun createV1Tables(db: SQLiteDatabase) {
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS samples (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts_ms INTEGER NOT NULL,
                bpm INTEGER NOT NULL,
                hrv_ms REAL,
                spo2 INTEGER,
                steps INTEGER,
                battery INTEGER,
                source TEXT NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL("CREATE INDEX IF NOT EXISTS idx_samples_ts ON samples(ts_ms DESC)")
    }

    private fun createV2Tables(db: SQLiteDatabase) {
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS hr_archive (
                epoch_secs INTEGER PRIMARY KEY,
                bpm INTEGER,
                rest_hr INTEGER,
                spo2 INTEGER
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS sleep_sessions (
                start_secs INTEGER PRIMARY KEY,
                end_secs INTEGER NOT NULL,
                bed_secs INTEGER,
                wake_secs INTEGER,
                score INTEGER,
                efficiency INTEGER,
                latency_min INTEGER,
                deep_min INTEGER NOT NULL DEFAULT 0,
                light_min INTEGER NOT NULL DEFAULT 0,
                rem_min INTEGER NOT NULL DEFAULT 0,
                awake_min INTEGER NOT NULL DEFAULT 0,
                nap_min INTEGER NOT NULL DEFAULT 0,
                total_sleep_min INTEGER NOT NULL DEFAULT 0,
                avg_hr INTEGER,
                min_hr INTEGER,
                max_hr INTEGER,
                avg_spo2 INTEGER,
                min_spo2 INTEGER,
                max_spo2 INTEGER,
                avg_hrv INTEGER,
                avg_breath_rate INTEGER,
                rdi REAL,
                wake_count INTEGER,
                turnover_count INTEGER,
                stages_json TEXT NOT NULL DEFAULT '[]'
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS blood_pressure (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts_ms INTEGER UNIQUE NOT NULL,
                systolic INTEGER NOT NULL,
                diastolic INTEGER NOT NULL,
                pulse INTEGER,
                posture TEXT NOT NULL DEFAULT 'sitting',
                location TEXT NOT NULL DEFAULT 'left_wrist',
                irregular INTEGER NOT NULL DEFAULT 0,
                note TEXT NOT NULL DEFAULT '',
                source TEXT NOT NULL DEFAULT 'manual'
            )
            """.trimIndent(),
        )
        db.execSQL("CREATE INDEX IF NOT EXISTS idx_bp_ts ON blood_pressure(ts_ms DESC)")
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS stress_records (
                start_secs INTEGER PRIMARY KEY,
                end_secs INTEGER NOT NULL,
                score INTEGER NOT NULL,
                level INTEGER NOT NULL,
                measure_type INTEGER NOT NULL DEFAULT 0
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS skin_temp_records (
                ts_ms INTEGER PRIMARY KEY,
                temp_c REAL NOT NULL,
                source TEXT NOT NULL DEFAULT 'watch_d3'
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS workouts (
                start_secs INTEGER PRIMARY KEY,
                end_secs INTEGER NOT NULL,
                sport_type INTEGER NOT NULL,
                duration_secs INTEGER NOT NULL,
                calories INTEGER NOT NULL,
                distance_m INTEGER NOT NULL,
                steps INTEGER NOT NULL,
                avg_hr INTEGER,
                max_hr INTEGER
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS daily_totals (
                day_ymd TEXT PRIMARY KEY,
                steps INTEGER NOT NULL,
                calories INTEGER NOT NULL,
                distance_m INTEGER NOT NULL,
                updated_ms INTEGER NOT NULL
            )
            """.trimIndent(),
        )
    }

    private fun createV3Tables(db: SQLiteDatabase) {
        runCatching {
            db.execSQL("ALTER TABLE workouts ADD COLUMN gps_json TEXT NOT NULL DEFAULT '[]'")
        }
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS ecg_records (
                start_ms INTEGER PRIMARY KEY,
                end_ms INTEGER NOT NULL,
                duration_secs INTEGER NOT NULL,
                avg_hr INTEGER NOT NULL,
                arrhythmia_type INTEGER NOT NULL,
                arrhythmia_label TEXT NOT NULL,
                user_symptoms INTEGER NOT NULL DEFAULT 0,
                app_version TEXT NOT NULL DEFAULT '',
                sample_rate_hz INTEGER NOT NULL DEFAULT 250,
                samples_json TEXT NOT NULL DEFAULT '[]'
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS hrv_records (
                ts_ms INTEGER PRIMARY KEY,
                rmssd_ms REAL NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS emotion_records (
                ts_ms INTEGER PRIMARY KEY,
                status INTEGER NOT NULL,
                valence INTEGER,
                arousal INTEGER
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS apnea_records (
                ts_ms INTEGER PRIMARY KEY,
                level INTEGER NOT NULL
            )
            """.trimIndent(),
        )
    }

    // ── Live samples ──

    fun insertSample(
        bpm: Int,
        hrvMs: Float?,
        spo2: Int?,
        steps: Int?,
        battery: Int?,
        source: String,
    ) {
        if (bpm <= 0) return
        val cv = ContentValues().apply {
            put("ts_ms", System.currentTimeMillis())
            put("bpm", bpm)
            if (hrvMs != null) put("hrv_ms", hrvMs) else putNull("hrv_ms")
            if (spo2 != null) put("spo2", spo2) else putNull("spo2")
            if (steps != null) put("steps", steps) else putNull("steps")
            if (battery != null) put("battery", battery) else putNull("battery")
            put("source", source)
        }
        writableDatabase.insert("samples", null, cv)
        writableDatabase.execSQL(
            "DELETE FROM samples WHERE id NOT IN (SELECT id FROM samples ORDER BY id DESC LIMIT 25000)",
        )
    }

    fun recentSamples(limit: Int = 120): List<HealthSampleRow> {
        val out = mutableListOf<HealthSampleRow>()
        readableDatabase.rawQuery(
            "SELECT ts_ms, bpm, hrv_ms, spo2, steps, battery, source FROM samples ORDER BY ts_ms DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                out.add(
                    HealthSampleRow(
                        tsMs = c.getLong(0),
                        bpm = c.getInt(1),
                        hrvMs = if (c.isNull(2)) null else c.getFloat(2),
                        spo2 = if (c.isNull(3)) null else c.getInt(3),
                        steps = if (c.isNull(4)) null else c.getInt(4),
                        battery = if (c.isNull(5)) null else c.getInt(5),
                        source = c.getString(6) ?: "watch",
                    ),
                )
            }
        }
        return out
    }

    fun totalCount(): Int {
        var total = 0
        for (tbl in listOf("samples", "hr_archive", "sleep_sessions", "blood_pressure", "stress_records", "skin_temp_records", "workouts", "ecg_records", "hrv_records")) {
            runCatching {
                readableDatabase.rawQuery("SELECT COUNT(*) FROM $tbl", null).use { c ->
                    if (c.moveToFirst()) total += c.getInt(0)
                }
            }
        }
        return total
    }

    // ── 24h Watch Archive (HR / Resting HR / SpO2) ──

    fun upsertArchivePoints(points: List<ArchivePointRow>) {
        if (points.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (p in points) {
                val cv = ContentValues().apply {
                    put("epoch_secs", p.epochSecs)
                    if (p.bpm != null) put("bpm", p.bpm) else putNull("bpm")
                    if (p.restHr != null) put("rest_hr", p.restHr) else putNull("rest_hr")
                    if (p.spo2 != null) put("spo2", p.spo2) else putNull("spo2")
                }
                db.insertWithOnConflict("hr_archive", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            }
            // Keep 30 days of archive
            val cutoff = (System.currentTimeMillis() / 1000L) - 30L * 86400L
            db.delete("hr_archive", "epoch_secs < ?", arrayOf(cutoff.toString()))
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recentArchivePoints(hoursBack: Int = 24, limit: Int = 1500): List<ArchivePointRow> {
        val cutoff = (System.currentTimeMillis() / 1000L) - hoursBack * 3600L
        val out = mutableListOf<ArchivePointRow>()
        readableDatabase.rawQuery(
            "SELECT epoch_secs, bpm, rest_hr, spo2 FROM hr_archive WHERE epoch_secs >= ? ORDER BY epoch_secs ASC LIMIT ?",
            arrayOf(cutoff.toString(), limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                out.add(
                    ArchivePointRow(
                        epochSecs = c.getLong(0),
                        bpm = if (c.isNull(1)) null else c.getInt(1),
                        restHr = if (c.isNull(2)) null else c.getInt(2),
                        spo2 = if (c.isNull(3)) null else c.getInt(3),
                    ),
                )
            }
        }
        return out
    }

    // ── TruSleep Sessions ──

    fun upsertSleepSessions(sessions: List<SleepSessionRow>) {
        if (sessions.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (s in sessions) {
                val stagesArr = JSONArray()
                for (st in s.stages) {
                    stagesArr.put(
                        JSONObject().apply {
                            put("s", st.startSecs)
                            put("e", st.endSecs)
                            put("t", st.stage)
                        },
                    )
                }
                val cv = ContentValues().apply {
                    put("start_secs", s.startSecs)
                    put("end_secs", s.endSecs)
                    s.bedSecs?.let { put("bed_secs", it) } ?: putNull("bed_secs")
                    s.wakeSecs?.let { put("wake_secs", it) } ?: putNull("wake_secs")
                    s.score?.let { put("score", it) } ?: putNull("score")
                    s.efficiency?.let { put("efficiency", it) } ?: putNull("efficiency")
                    s.latencyMin?.let { put("latency_min", it) } ?: putNull("latency_min")
                    put("deep_min", s.deepMin)
                    put("light_min", s.lightMin)
                    put("rem_min", s.remMin)
                    put("awake_min", s.awakeMin)
                    put("nap_min", s.napMin)
                    put("total_sleep_min", s.totalSleepMin)
                    s.avgHr?.let { put("avg_hr", it) } ?: putNull("avg_hr")
                    s.minHr?.let { put("min_hr", it) } ?: putNull("min_hr")
                    s.maxHr?.let { put("max_hr", it) } ?: putNull("max_hr")
                    s.avgSpo2?.let { put("avg_spo2", it) } ?: putNull("avg_spo2")
                    s.minSpo2?.let { put("min_spo2", it) } ?: putNull("min_spo2")
                    s.maxSpo2?.let { put("max_spo2", it) } ?: putNull("max_spo2")
                    s.avgHrv?.let { put("avg_hrv", it) } ?: putNull("avg_hrv")
                    s.avgBreathRate?.let { put("avg_breath_rate", it) } ?: putNull("avg_breath_rate")
                    s.rdi?.let { put("rdi", it) } ?: putNull("rdi")
                    s.wakeCount?.let { put("wake_count", it) } ?: putNull("wake_count")
                    s.turnoverCount?.let { put("turnover_count", it) } ?: putNull("turnover_count")
                    put("stages_json", stagesArr.toString())
                }
                db.insertWithOnConflict("sleep_sessions", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recentSleepSessions(limit: Int = 30): List<SleepSessionRow> {
        val out = mutableListOf<SleepSessionRow>()
        readableDatabase.rawQuery(
            """
            SELECT start_secs, end_secs, bed_secs, wake_secs, score, efficiency, latency_min,
                   deep_min, light_min, rem_min, awake_min, nap_min, total_sleep_min,
                   avg_hr, min_hr, max_hr, avg_spo2, min_spo2, max_spo2,
                   avg_hrv, avg_breath_rate, rdi, wake_count, turnover_count, stages_json
            FROM sleep_sessions ORDER BY end_secs DESC LIMIT ?
            """.trimIndent(),
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                val stages = mutableListOf<SleepStagePoint>()
                runCatching {
                    val arr = JSONArray(c.getString(24) ?: "[]")
                    for (i in 0 until arr.length()) {
                        val o = arr.getJSONObject(i)
                        stages.add(SleepStagePoint(o.getLong("s"), o.getLong("e"), o.getInt("t")))
                    }
                }
                out.add(
                    SleepSessionRow(
                        startSecs = c.getLong(0),
                        endSecs = c.getLong(1),
                        bedSecs = if (c.isNull(2)) null else c.getLong(2),
                        wakeSecs = if (c.isNull(3)) null else c.getLong(3),
                        score = if (c.isNull(4)) null else c.getInt(4),
                        efficiency = if (c.isNull(5)) null else c.getInt(5),
                        latencyMin = if (c.isNull(6)) null else c.getInt(6),
                        deepMin = c.getInt(7),
                        lightMin = c.getInt(8),
                        remMin = c.getInt(9),
                        awakeMin = c.getInt(10),
                        napMin = c.getInt(11),
                        totalSleepMin = c.getInt(12),
                        avgHr = if (c.isNull(13)) null else c.getInt(13),
                        minHr = if (c.isNull(14)) null else c.getInt(14),
                        maxHr = if (c.isNull(15)) null else c.getInt(15),
                        avgSpo2 = if (c.isNull(16)) null else c.getInt(16),
                        minSpo2 = if (c.isNull(17)) null else c.getInt(17),
                        maxSpo2 = if (c.isNull(18)) null else c.getInt(18),
                        avgHrv = if (c.isNull(19)) null else c.getInt(19),
                        avgBreathRate = if (c.isNull(20)) null else c.getInt(20),
                        rdi = if (c.isNull(21)) null else c.getFloat(21),
                        wakeCount = if (c.isNull(22)) null else c.getInt(22),
                        turnoverCount = if (c.isNull(23)) null else c.getInt(23),
                        stages = stages,
                    ),
                )
            }
        }
        return out
    }

    // ── Blood Pressure ──

    fun upsertBloodPressure(row: BloodPressureRow) {
        if (row.systolic !in 50..260 || row.diastolic !in 30..180) return
        val cv = ContentValues().apply {
            put("ts_ms", row.tsMs)
            put("systolic", row.systolic)
            put("diastolic", row.diastolic)
            row.pulse?.let { put("pulse", it) } ?: putNull("pulse")
            put("posture", row.posture)
            put("location", row.location)
            put("irregular", if (row.irregularPulse) 1 else 0)
            put("note", row.note)
            put("source", row.source)
        }
        writableDatabase.insertWithOnConflict("blood_pressure", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
    }

    fun deleteBloodPressure(tsMs: Long) {
        writableDatabase.delete("blood_pressure", "ts_ms = ?", arrayOf(tsMs.toString()))
    }

    fun recentBloodPressure(limit: Int = 60): List<BloodPressureRow> {
        val out = mutableListOf<BloodPressureRow>()
        readableDatabase.rawQuery(
            "SELECT id, ts_ms, systolic, diastolic, pulse, posture, location, irregular, note, source FROM blood_pressure ORDER BY ts_ms DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                out.add(
                    BloodPressureRow(
                        id = c.getLong(0),
                        tsMs = c.getLong(1),
                        systolic = c.getInt(2),
                        diastolic = c.getInt(3),
                        pulse = if (c.isNull(4)) null else c.getInt(4),
                        posture = c.getString(5) ?: "sitting",
                        location = c.getString(6) ?: "left_wrist",
                        irregularPulse = c.getInt(7) != 0,
                        note = c.getString(8) ?: "",
                        source = c.getString(9) ?: "manual",
                    ),
                )
            }
        }
        return out
    }

    // ── Continuous Stress ──

    fun upsertStressRecords(rows: List<StressRow>) {
        if (rows.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (r in rows) {
                val cv = ContentValues().apply {
                    put("start_secs", r.startSecs)
                    put("end_secs", r.endSecs)
                    put("score", r.score)
                    put("level", r.level)
                    put("measure_type", r.measureType)
                }
                db.insertWithOnConflict("stress_records", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            }
            val cutoff = (System.currentTimeMillis() / 1000L) - 30L * 86400L
            db.delete("stress_records", "start_secs < ?", arrayOf(cutoff.toString()))
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recentStressRecords(hoursBack: Int = 48, limit: Int = 400): List<StressRow> {
        val cutoff = (System.currentTimeMillis() / 1000L) - hoursBack * 3600L
        val out = mutableListOf<StressRow>()
        readableDatabase.rawQuery(
            "SELECT start_secs, end_secs, score, level, measure_type FROM stress_records WHERE start_secs >= ? ORDER BY start_secs ASC LIMIT ?",
            arrayOf(cutoff.toString(), limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                out.add(
                    StressRow(
                        startSecs = c.getLong(0),
                        endSecs = c.getLong(1),
                        score = c.getInt(2),
                        level = c.getInt(3),
                        measureType = c.getInt(4),
                    ),
                )
            }
        }
        return out
    }

    // ── Skin Temperature ──

    fun upsertSkinTemp(row: SkinTempRow) {
        if (row.tempC < 25f || row.tempC > 45f) return
        val cv = ContentValues().apply {
            put("ts_ms", row.tsMs)
            put("temp_c", row.tempC)
            put("source", row.source)
        }
        writableDatabase.insertWithOnConflict("skin_temp_records", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
    }

    fun recentSkinTemp(limit: Int = 60): List<SkinTempRow> {
        val out = mutableListOf<SkinTempRow>()
        readableDatabase.rawQuery(
            "SELECT ts_ms, temp_c, source FROM skin_temp_records ORDER BY ts_ms DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                out.add(SkinTempRow(c.getLong(0), c.getFloat(1), c.getString(2) ?: "watch_d3"))
            }
        }
        return out
    }

    // ── Workouts (with optional GPS tracks) ──

    fun upsertWorkouts(rows: List<WorkoutRow>) {
        if (rows.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (w in rows) {
                val gpsArr = JSONArray()
                for (pt in w.gpsPoints) {
                    gpsArr.put(
                        JSONObject().apply {
                            put("t", pt.tsSecs)
                            put("la", pt.lat)
                            put("lo", pt.lon)
                            pt.alt?.let { put("al", it.toDouble()) }
                            if (pt.pause) put("p", 1)
                        },
                    )
                }
                val cv = ContentValues().apply {
                    put("start_secs", w.startSecs)
                    put("end_secs", w.endSecs)
                    put("sport_type", w.sportType)
                    put("duration_secs", w.durationSecs)
                    put("calories", w.calories)
                    put("distance_m", w.distanceM)
                    put("steps", w.steps)
                    w.avgHr?.let { put("avg_hr", it) } ?: putNull("avg_hr")
                    w.maxHr?.let { put("max_hr", it) } ?: putNull("max_hr")
                    put("gps_json", gpsArr.toString())
                }
                db.insertWithOnConflict("workouts", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recentWorkouts(limit: Int = 30): List<WorkoutRow> {
        val out = mutableListOf<WorkoutRow>()
        readableDatabase.rawQuery(
            "SELECT start_secs, end_secs, sport_type, duration_secs, calories, distance_m, steps, avg_hr, max_hr, gps_json FROM workouts ORDER BY start_secs DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                val pts = mutableListOf<GpsPointRow>()
                runCatching {
                    val arr = JSONArray(c.getString(9) ?: "[]")
                    for (i in 0 until arr.length()) {
                        val o = arr.getJSONObject(i)
                        pts.add(
                            GpsPointRow(
                                tsSecs = o.getLong("t"),
                                lat = o.getDouble("la"),
                                lon = o.getDouble("lo"),
                                alt = if (o.has("al")) o.getDouble("al").toFloat() else null,
                                pause = o.optInt("p", 0) != 0,
                            ),
                        )
                    }
                }
                out.add(
                    WorkoutRow(
                        startSecs = c.getLong(0),
                        endSecs = c.getLong(1),
                        sportType = c.getInt(2),
                        durationSecs = c.getInt(3),
                        calories = c.getInt(4),
                        distanceM = c.getInt(5),
                        steps = c.getInt(6),
                        avgHr = if (c.isNull(7)) null else c.getInt(7),
                        maxHr = if (c.isNull(8)) null else c.getInt(8),
                        gpsPoints = pts,
                    ),
                )
            }
        }
        return out
    }

    // ── ECG Records ──

    fun upsertEcgRecords(rows: List<EcgRow>) {
        if (rows.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (r in rows) {
                val arr = JSONArray()
                for (v in r.samples) arr.put(v.toDouble())
                val cv = ContentValues().apply {
                    put("start_ms", r.startMs)
                    put("end_ms", r.endMs)
                    put("duration_secs", r.durationSecs)
                    put("avg_hr", r.avgHr)
                    put("arrhythmia_type", r.arrhythmiaType)
                    put("arrhythmia_label", r.arrhythmiaLabel)
                    put("user_symptoms", r.userSymptoms)
                    put("app_version", r.appVersion)
                    put("sample_rate_hz", r.sampleRateHz)
                    put("samples_json", arr.toString())
                }
                db.insertWithOnConflict("ecg_records", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recentEcgRecords(limit: Int = 20): List<EcgRow> {
        val out = mutableListOf<EcgRow>()
        readableDatabase.rawQuery(
            "SELECT start_ms, end_ms, duration_secs, avg_hr, arrhythmia_type, arrhythmia_label, user_symptoms, app_version, sample_rate_hz, samples_json FROM ecg_records ORDER BY start_ms DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                val samples = mutableListOf<Float>()
                runCatching {
                    val arr = JSONArray(c.getString(9) ?: "[]")
                    for (i in 0 until arr.length()) samples.add(arr.getDouble(i).toFloat())
                }
                out.add(
                    EcgRow(
                        startMs = c.getLong(0),
                        endMs = c.getLong(1),
                        durationSecs = c.getInt(2),
                        avgHr = c.getInt(3),
                        arrhythmiaType = c.getInt(4),
                        arrhythmiaLabel = c.getString(5) ?: "ECG",
                        userSymptoms = c.getInt(6),
                        appVersion = c.getString(7) ?: "",
                        sampleRateHz = c.getInt(8),
                        samples = samples,
                    ),
                )
            }
        }
        return out
    }

    // ── Daytime HRV (500044), Emotion (500031), Sleep Apnea (500002) ──

    fun upsertHrvRecords(rows: List<HrvRow>) {
        if (rows.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (r in rows) {
                if (r.rmssdMs < 1f || r.rmssdMs > 300f) continue
                val cv = ContentValues().apply {
                    put("ts_ms", r.tsMs)
                    put("rmssd_ms", r.rmssdMs)
                }
                db.insertWithOnConflict("hrv_records", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recentHrvRecords(limit: Int = 80): List<HrvRow> {
        val out = mutableListOf<HrvRow>()
        readableDatabase.rawQuery(
            "SELECT ts_ms, rmssd_ms FROM hrv_records ORDER BY ts_ms DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) out.add(HrvRow(c.getLong(0), c.getFloat(1)))
        }
        return out
    }

    fun upsertEmotionRecords(rows: List<EmotionRow>) {
        if (rows.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (r in rows) {
                val cv = ContentValues().apply {
                    put("ts_ms", r.tsMs)
                    put("status", r.status)
                    r.valence?.let { put("valence", it) } ?: putNull("valence")
                    r.arousal?.let { put("arousal", it) } ?: putNull("arousal")
                }
                db.insertWithOnConflict("emotion_records", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recentEmotionRecords(limit: Int = 40): List<EmotionRow> {
        val out = mutableListOf<EmotionRow>()
        readableDatabase.rawQuery(
            "SELECT ts_ms, status, valence, arousal FROM emotion_records ORDER BY ts_ms DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                out.add(
                    EmotionRow(
                        tsMs = c.getLong(0),
                        status = c.getInt(1),
                        valence = if (c.isNull(2)) null else c.getInt(2),
                        arousal = if (c.isNull(3)) null else c.getInt(3),
                    ),
                )
            }
        }
        return out
    }

    fun upsertApneaRecords(rows: List<ApneaRow>) {
        if (rows.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (r in rows) {
                val cv = ContentValues().apply {
                    put("ts_ms", r.tsMs)
                    put("level", r.level)
                }
                db.insertWithOnConflict("apnea_records", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recentApneaRecords(limit: Int = 20): List<ApneaRow> {
        val out = mutableListOf<ApneaRow>()
        readableDatabase.rawQuery(
            "SELECT ts_ms, level FROM apnea_records ORDER BY ts_ms DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) out.add(ApneaRow(c.getLong(0), c.getInt(1)))
        }
        return out
    }

    // ── Daily Activity Totals ──

    fun upsertDailyTotal(steps: Int, calories: Int, distanceM: Int) {
        val day = SimpleDateFormat("yyyy-MM-dd", Locale.US).format(Date())
        val cv = ContentValues().apply {
            put("day_ymd", day)
            put("steps", steps)
            put("calories", calories)
            put("distance_m", distanceM)
            put("updated_ms", System.currentTimeMillis())
        }
        writableDatabase.insertWithOnConflict("daily_totals", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
    }

    fun recentDailyTotals(limit: Int = 14): List<DailyTotalRow> {
        val out = mutableListOf<DailyTotalRow>()
        readableDatabase.rawQuery(
            "SELECT day_ymd, steps, calories, distance_m, updated_ms FROM daily_totals ORDER BY day_ymd DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                out.add(DailyTotalRow(c.getString(0), c.getInt(1), c.getInt(2), c.getInt(3), c.getLong(4)))
            }
        }
        return out
    }

    // ── Full Multi-Metric CSV Export ──

    fun exportCsvFile(): File {
        val dir = File(appContext.cacheDir, "exports").apply { mkdirs() }
        val file = File(dir, "NyadesPulse_Health.csv")
        val iso = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US).apply {
            timeZone = TimeZone.getTimeZone("UTC")
        }
        file.bufferedWriter().use { w ->
            w.appendLine("type,timestamp_utc,value1,value2,value3,value4,source")
            for (r in recentSamples(5000).reversed()) {
                w.appendLine("live_hr,${iso.format(Date(r.tsMs))},${r.bpm},${r.hrvMs ?: ""},${r.spo2 ?: ""},${r.steps ?: ""},${r.source}")
            }
            for (a in recentArchivePoints(hoursBack = 168, limit = 5000)) {
                w.appendLine("archive_hr,${iso.format(Date(a.epochSecs * 1000L))},${a.bpm ?: ""},${a.restHr ?: ""},${a.spo2 ?: ""},,watch_d3")
            }
            for (sl in recentSleepSessions(30).reversed()) {
                w.appendLine("sleep,${iso.format(Date(sl.startSecs * 1000L))},${sl.totalSleepMin}m,score=${sl.score ?: ""},deep=${sl.deepMin}m,rem=${sl.remMin}m,watch_d3")
            }
            for (bp in recentBloodPressure(100).reversed()) {
                w.appendLine("blood_pressure,${iso.format(Date(bp.tsMs))},${bp.systolic}/${bp.diastolic},${bp.pulse ?: ""},${bp.posture},${bp.location},${bp.source}")
            }
            for (st in recentStressRecords(hoursBack = 168, limit = 2000)) {
                w.appendLine("stress,${iso.format(Date(st.startSecs * 1000L))},${st.score},level=${st.level},,,watch_d3")
            }
            for (t in recentSkinTemp(200).reversed()) {
                w.appendLine("skin_temp,${iso.format(Date(t.tsMs))},${"%.2f".format(Locale.US, t.tempC)},,,,${t.source}")
            }
            for (h in recentHrvRecords(200).reversed()) {
                w.appendLine("hrv,${iso.format(Date(h.tsMs))},${"%.1f".format(Locale.US, h.rmssdMs)},,,,watch_d3")
            }
            for (e in recentEcgRecords(50).reversed()) {
                w.appendLine("ecg,${iso.format(Date(e.startMs))},${e.avgHr}bpm,${e.arrhythmiaLabel},${e.durationSecs}s,${e.samples.size}pts,watch_d3")
            }
            for (d in recentDailyTotals(30).reversed()) {
                w.appendLine("daily_total,${d.dayYmd},${d.steps}steps,${d.calories}kcal,${d.distanceM}m,,watch_d3")
            }
        }
        return file
    }

    fun exportGpxFile(workout: WorkoutRow, title: String, gpxXml: String): File {
        val dir = File(appContext.cacheDir, "exports").apply { mkdirs() }
        val safe = title.replace(Regex("[^A-Za-z0-9_-]"), "_").take(24)
        val file = File(dir, "NyadesPulse_${safe}_${workout.startSecs}.gpx")
        file.writeText(gpxXml, Charsets.UTF_8)
        return file
    }
}
