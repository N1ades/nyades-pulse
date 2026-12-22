package com.nyades.pulse.data

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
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

class PulseDatabase(private val appContext: Context) :
    SQLiteOpenHelper(appContext, "nyades_pulse.db", null, 1) {

    override fun onCreate(db: SQLiteDatabase) {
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

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) = Unit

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
        // Keep DB tidy (max 25,000 rows)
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
        readableDatabase.rawQuery("SELECT COUNT(*) FROM samples", null).use { c ->
            return if (c.moveToFirst()) c.getInt(0) else 0
        }
    }

    fun exportCsvFile(): File {
        val dir = File(appContext.cacheDir, "exports").apply { mkdirs() }
        val file = File(dir, "NyadesPulse_Health.csv")
        val iso = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US).apply {
            timeZone = TimeZone.getTimeZone("UTC")
        }
        val rows = recentSamples(10000).reversed()
        file.bufferedWriter().use { w ->
            w.appendLine("timestamp_utc,bpm,hrv_ms,spo2_pct,steps,battery_pct,source")
            for (r in rows) {
                val ts = iso.format(Date(r.tsMs))
                val hrv = r.hrvMs?.let { "%.1f".format(Locale.US, it) } ?: ""
                val sp = r.spo2?.toString() ?: ""
                val st = r.steps?.toString() ?: ""
                val bat = r.battery?.toString() ?: ""
                w.appendLine("$ts,${r.bpm},$hrv,$sp,$st,$bat,${r.source}")
            }
        }
        return file
    }
}
