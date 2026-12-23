package com.nyades.pulse.health

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.health.connect.client.HealthConnectClient
import androidx.health.connect.client.permission.HealthPermission
import androidx.health.connect.client.records.BloodPressureRecord
import androidx.health.connect.client.records.DistanceRecord
import androidx.health.connect.client.records.ExerciseSessionRecord
import androidx.health.connect.client.records.HeartRateRecord
import androidx.health.connect.client.records.HeartRateVariabilityRmssdRecord
import androidx.health.connect.client.records.OxygenSaturationRecord
import androidx.health.connect.client.records.Record
import androidx.health.connect.client.records.RespiratoryRateRecord
import androidx.health.connect.client.records.RestingHeartRateRecord
import androidx.health.connect.client.records.SleepSessionRecord
import androidx.health.connect.client.records.StepsRecord
import androidx.health.connect.client.records.TotalCaloriesBurnedRecord
import androidx.health.connect.client.records.metadata.Device
import androidx.health.connect.client.records.metadata.Metadata
import androidx.health.connect.client.request.ReadRecordsRequest
import androidx.health.connect.client.time.TimeRangeFilter
import androidx.health.connect.client.units.Energy
import androidx.health.connect.client.units.Length
import androidx.health.connect.client.units.Percentage
import androidx.health.connect.client.units.Pressure
import com.nyades.pulse.data.BloodPressureRow
import com.nyades.pulse.data.PulseDatabase
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset

data class HealthConnectStatus(
    val available: Boolean = false,
    val googleFitInstalled: Boolean = false,
    val grantedCount: Int = 0,
    val totalCount: Int = 0,
    val grantedPermissions: Set<String> = emptySet(),
    val statusText: String = "Checking…",
)

data class HealthSyncResult(
    val ok: Boolean,
    val summary: String,
    val pushedCount: Int = 0,
    val importedBpCount: Int = 0,
)

/**
 * First-class Android Health Connect bridge that syncs Huawei Watch D3 telemetry directly into
 * Google Fit (via Health Connect) with deterministic clientRecordIds for zero-duplicate upserts.
 */
object HealthConnectManager {
    private const val TAG = "NyadesHealthConnect"
    private const val GOOGLE_FIT_PKG = "com.google.android.apps.fitness"

    val REQUIRED_PERMISSIONS: Set<String> = setOf(
        HealthPermission.getWritePermission(HeartRateRecord::class),
        HealthPermission.getReadPermission(HeartRateRecord::class),
        HealthPermission.getWritePermission(RestingHeartRateRecord::class),
        HealthPermission.getWritePermission(HeartRateVariabilityRmssdRecord::class),
        HealthPermission.getWritePermission(BloodPressureRecord::class),
        HealthPermission.getReadPermission(BloodPressureRecord::class),
        HealthPermission.getWritePermission(SleepSessionRecord::class),
        HealthPermission.getWritePermission(OxygenSaturationRecord::class),
        HealthPermission.getWritePermission(StepsRecord::class),
        HealthPermission.getWritePermission(TotalCaloriesBurnedRecord::class),
        HealthPermission.getWritePermission(DistanceRecord::class),
        HealthPermission.getWritePermission(RespiratoryRateRecord::class),
        HealthPermission.getWritePermission(ExerciseSessionRecord::class),
    )

    fun isGoogleFitInstalled(context: Context): Boolean {
        return runCatching {
            context.packageManager.getPackageInfo(GOOGLE_FIT_PKG, 0)
            true
        }.getOrDefault(false)
    }

    suspend fun checkStatus(context: Context): HealthConnectStatus {
        val fitInstalled = isGoogleFitInstalled(context)
        val sdkStatus = runCatching { HealthConnectClient.getSdkStatus(context) }
            .getOrDefault(HealthConnectClient.SDK_UNAVAILABLE)
        if (sdkStatus != HealthConnectClient.SDK_AVAILABLE) {
            val txt = when (sdkStatus) {
                HealthConnectClient.SDK_UNAVAILABLE_PROVIDER_UPDATE_REQUIRED ->
                    "Install or update Health Connect"
                else -> "Health Connect unavailable on this device"
            }
            return HealthConnectStatus(
                available = false,
                googleFitInstalled = fitInstalled,
                grantedCount = 0,
                totalCount = REQUIRED_PERMISSIONS.size,
                statusText = txt,
            )
        }
        return runCatching {
            val client = HealthConnectClient.getOrCreate(context)
            val granted = client.permissionController.getGrantedPermissions()
            val matched = granted.intersect(REQUIRED_PERMISSIONS)
            val txt = when {
                matched.size == REQUIRED_PERMISSIONS.size ->
                    if (fitInstalled) "Connected · Syncing to Google Fit" else "Health Connect Ready"
                matched.isNotEmpty() ->
                    "Partial access (${matched.size}/${REQUIRED_PERMISSIONS.size})"
                else -> "Tap Connect to grant permissions"
            }
            HealthConnectStatus(
                available = true,
                googleFitInstalled = fitInstalled,
                grantedCount = matched.size,
                totalCount = REQUIRED_PERMISSIONS.size,
                grantedPermissions = matched,
                statusText = txt,
            )
        }.getOrElse { e ->
            HealthConnectStatus(
                available = false,
                googleFitInstalled = fitInstalled,
                totalCount = REQUIRED_PERMISSIONS.size,
                statusText = "Health Connect error: ${e.message}",
            )
        }
    }

    fun openGoogleFit(context: Context): Boolean {
        val pm = context.packageManager
        val launch = pm.getLaunchIntentForPackage(GOOGLE_FIT_PKG)
        if (launch != null) {
            launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(launch)
            return true
        }
        return runCatching {
            context.startActivity(
                Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=$GOOGLE_FIT_PKG")).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                },
            )
            true
        }.getOrDefault(false)
    }

    fun openHealthConnectSettings(context: Context) {
        val action = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            "android.health.connect.action.HEALTH_HOME_SETTINGS"
        } else {
            HealthConnectClient.ACTION_HEALTH_CONNECT_SETTINGS
        }
        runCatching {
            context.startActivity(Intent(action).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }.onFailure {
            runCatching {
                context.startActivity(
                    Intent(HealthConnectClient.ACTION_HEALTH_CONNECT_SETTINGS)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                )
            }
        }
    }

    suspend fun syncAll(
        context: Context,
        db: PulseDatabase,
        watchModel: String,
    ): HealthSyncResult {
        val status = checkStatus(context)
        if (!status.available) {
            return HealthSyncResult(false, status.statusText)
        }
        val granted = status.grantedPermissions
        if (granted.isEmpty()) {
            return HealthSyncResult(false, "Grant Health Connect permissions first")
        }

        val client = HealthConnectClient.getOrCreate(context)
        val zone = ZoneId.systemDefault()
        val device = Device(
            type = Device.TYPE_WATCH,
            manufacturer = "HUAWEI",
            model = watchModel.ifBlank { "Watch D3" },
        )
        val ver = System.currentTimeMillis()
        val records = mutableListOf<Record>()
        var cSleep = 0
        var cHr = 0
        var cBp = 0
        var cSpo2 = 0
        var cActivity = 0
        var cWorkouts = 0
        var importedBp = 0

        fun zoneOffsetAt(inst: Instant): ZoneOffset = zone.rules.getOffset(inst)

        // 1. Sleep Sessions + Stages + Sleep Respiratory Rate + Sleep HRV
        val canWriteSleep = granted.contains(HealthPermission.getWritePermission(SleepSessionRecord::class))
        val canWriteResp = granted.contains(HealthPermission.getWritePermission(RespiratoryRateRecord::class))
        val canWriteHrv = granted.contains(HealthPermission.getWritePermission(HeartRateVariabilityRmssdRecord::class))
        if (canWriteSleep || canWriteResp || canWriteHrv) {
            val sleeps = db.recentSleepSessions(14)
            for (s in sleeps) {
                val st = Instant.ofEpochSecond(s.startSecs)
                val en = Instant.ofEpochSecond(s.endSecs)
                if (!en.isAfter(st)) continue
                if (canWriteSleep) {
                    val stages = s.stages.mapNotNull { seg ->
                        val ss = Instant.ofEpochSecond(seg.startSecs)
                        val se = Instant.ofEpochSecond(seg.endSecs)
                        if (!se.isAfter(ss)) return@mapNotNull null
                        val hcStage = when (seg.stage) {
                            1 -> SleepSessionRecord.STAGE_TYPE_LIGHT
                            2 -> SleepSessionRecord.STAGE_TYPE_DEEP
                            3 -> SleepSessionRecord.STAGE_TYPE_REM
                            4 -> SleepSessionRecord.STAGE_TYPE_AWAKE
                            else -> SleepSessionRecord.STAGE_TYPE_SLEEPING
                        }
                        SleepSessionRecord.Stage(startTime = ss, endTime = se, stage = hcStage)
                    }
                    val notes = buildString {
                        s.score?.let { append("TruSleep Score: $it/100") }
                        s.efficiency?.let {
                            if (isNotEmpty()) append(" · ")
                            append("Efficiency: $it%")
                        }
                        s.avgHr?.let {
                            if (isNotEmpty()) append(" · ")
                            append("Avg HR: $it bpm")
                        }
                    }.ifBlank { null }
                    records.add(
                        SleepSessionRecord(
                            startTime = st,
                            startZoneOffset = zoneOffsetAt(st),
                            endTime = en,
                            endZoneOffset = zoneOffsetAt(en),
                            title = "Watch D3 TruSleep",
                            notes = notes,
                            stages = stages,
                            metadata = Metadata.autoRecorded(
                                device = device,
                                clientRecordId = "nyades_sleep_${s.startSecs}",
                                clientRecordVersion = ver,
                            ),
                        ),
                    )
                    cSleep++
                }
                if (canWriteResp && s.avgBreathRate != null) {
                    records.add(
                        RespiratoryRateRecord(
                            time = en,
                            zoneOffset = zoneOffsetAt(en),
                            rate = s.avgBreathRate.toDouble(),
                            metadata = Metadata.autoRecorded(
                                device = device,
                                clientRecordId = "nyades_br_${s.startSecs}",
                                clientRecordVersion = ver,
                            ),
                        ),
                    )
                }
                if (canWriteHrv && s.avgHrv != null) {
                    records.add(
                        HeartRateVariabilityRmssdRecord(
                            time = en,
                            zoneOffset = zoneOffsetAt(en),
                            heartRateVariabilityMillis = s.avgHrv.toDouble().coerceIn(1.0, 2000.0),
                            metadata = Metadata.autoRecorded(
                                device = device,
                                clientRecordId = "nyades_sleep_hrv_${s.startSecs}",
                                clientRecordVersion = ver,
                            ),
                        ),
                    )
                }
            }
        }

        // 2. 24h Watch Archive HR + Resting HR + SpO2 (plus recent live HR/HRV samples)
        val canWriteHr = granted.contains(HealthPermission.getWritePermission(HeartRateRecord::class))
        val canWriteRhr = granted.contains(HealthPermission.getWritePermission(RestingHeartRateRecord::class))
        val canWriteSpo2 = granted.contains(HealthPermission.getWritePermission(OxygenSaturationRecord::class))
        val archive = db.recentArchivePoints(hoursBack = 72, limit = 1500)
        if (canWriteHr) {
            // Group archive BPM into hourly HeartRateRecord series for clean Google Fit charts
            val byHour = archive.filter { it.bpm != null }.groupBy { it.epochSecs / 3600L }
            for ((hourBucket, pts) in byHour) {
                val sorted = pts.sortedBy { it.epochSecs }
                val st = Instant.ofEpochSecond(sorted.first().epochSecs)
                val enRaw = Instant.ofEpochSecond(sorted.last().epochSecs)
                val en = if (enRaw.isAfter(st)) enRaw else st.plusSeconds(1)
                val samples = sorted.map {
                    HeartRateRecord.Sample(
                        time = Instant.ofEpochSecond(it.epochSecs),
                        beatsPerMinute = it.bpm!!.toLong().coerceIn(30L, 230L),
                    )
                }
                records.add(
                    HeartRateRecord(
                        startTime = st,
                        startZoneOffset = zoneOffsetAt(st),
                        endTime = en,
                        endZoneOffset = zoneOffsetAt(en),
                        samples = samples,
                        metadata = Metadata.autoRecorded(
                            device = device,
                            clientRecordId = "nyades_hr_hour_$hourBucket",
                            clientRecordVersion = ver,
                        ),
                    ),
                )
                cHr += samples.size
            }
            // Also include live samples from last 24h grouped by 15-min bucket
            val liveCutoff = System.currentTimeMillis() - 24L * 3600_000L
            val liveSamples = db.recentSamples(600).filter { it.tsMs >= liveCutoff }
            val byQtr = liveSamples.groupBy { it.tsMs / 900_000L }
            for ((bucket, pts) in byQtr) {
                val sorted = pts.sortedBy { it.tsMs }
                val st = Instant.ofEpochMilli(sorted.first().tsMs)
                val enRaw = Instant.ofEpochMilli(sorted.last().tsMs)
                val en = if (enRaw.isAfter(st)) enRaw else st.plusSeconds(1)
                val samples = sorted.map {
                    HeartRateRecord.Sample(
                        time = Instant.ofEpochMilli(it.tsMs),
                        beatsPerMinute = it.bpm.toLong().coerceIn(30L, 230L),
                    )
                }
                records.add(
                    HeartRateRecord(
                        startTime = st,
                        startZoneOffset = zoneOffsetAt(st),
                        endTime = en,
                        endZoneOffset = zoneOffsetAt(en),
                        samples = samples,
                        metadata = Metadata.autoRecorded(
                            device = device,
                            clientRecordId = "nyades_live_hr_$bucket",
                            clientRecordVersion = ver,
                        ),
                    ),
                )
                cHr += samples.size
                if (canWriteHrv) {
                    val hrvAvg = sorted.mapNotNull { it.hrvMs }.takeIf { it.isNotEmpty() }?.average()
                    if (hrvAvg != null && hrvAvg in 1.0..1000.0) {
                        records.add(
                            HeartRateVariabilityRmssdRecord(
                                time = en,
                                zoneOffset = zoneOffsetAt(en),
                                heartRateVariabilityMillis = hrvAvg,
                                metadata = Metadata.autoRecorded(
                                    device = device,
                                    clientRecordId = "nyades_live_hrv_$bucket",
                                    clientRecordVersion = ver,
                                ),
                            ),
                        )
                    }
                }
            }
        }
        if (canWriteRhr) {
            val latestRhrByDay = archive.filter { it.restHr != null }
                .groupBy { Instant.ofEpochSecond(it.epochSecs).atZone(zone).toLocalDate() }
            for ((day, pts) in latestRhrByDay) {
                val p = pts.maxByOrNull { it.epochSecs } ?: continue
                val inst = Instant.ofEpochSecond(p.epochSecs)
                records.add(
                    RestingHeartRateRecord(
                        time = inst,
                        zoneOffset = zoneOffsetAt(inst),
                        beatsPerMinute = p.restHr!!.toLong().coerceIn(30L, 140L),
                        metadata = Metadata.autoRecorded(
                            device = device,
                            clientRecordId = "nyades_rhr_$day",
                            clientRecordVersion = ver,
                        ),
                    ),
                )
            }
        }
        if (canWriteSpo2) {
            for (p in archive.filter { it.spo2 != null }.takeLast(120)) {
                val inst = Instant.ofEpochSecond(p.epochSecs)
                records.add(
                    OxygenSaturationRecord(
                        time = inst,
                        zoneOffset = zoneOffsetAt(inst),
                        percentage = Percentage(p.spo2!!.toDouble().coerceIn(70.0, 100.0)),
                        metadata = Metadata.autoRecorded(
                            device = device,
                            clientRecordId = "nyades_spo2_${p.epochSecs}",
                            clientRecordVersion = ver,
                        ),
                    ),
                )
                cSpo2++
            }
        }

        // 2b. Daytime Watch D3 HRV (DictSync 500044)
        if (canWriteHrv) {
            for (h in db.recentHrvRecords(60)) {
                val inst = Instant.ofEpochMilli(h.tsMs)
                records.add(
                    HeartRateVariabilityRmssdRecord(
                        time = inst,
                        zoneOffset = zoneOffsetAt(inst),
                        heartRateVariabilityMillis = h.rmssdMs.toDouble().coerceIn(1.0, 2000.0),
                        metadata = Metadata.autoRecorded(
                            device = device,
                            clientRecordId = "nyades_d3_hrv_${h.tsMs}",
                            clientRecordVersion = ver,
                        ),
                    ),
                )
            }
        }

        // 3. Blood Pressure (Push Watch D3 & Manual readings -> Health Connect -> Google Fit!)
        val canWriteBp = granted.contains(HealthPermission.getWritePermission(BloodPressureRecord::class))
        if (canWriteBp) {
            val bps = db.recentBloodPressure(60)
            for (bp in bps) {
                if (bp.source == "health_connect") continue
                val inst = Instant.ofEpochMilli(bp.tsMs)
                val pos = when (bp.posture) {
                    "lying" -> BloodPressureRecord.BODY_POSITION_LYING_DOWN
                    "standing" -> BloodPressureRecord.BODY_POSITION_STANDING_UP
                    else -> BloodPressureRecord.BODY_POSITION_SITTING_DOWN
                }
                val loc = when (bp.location) {
                    "right_wrist" -> BloodPressureRecord.MEASUREMENT_LOCATION_RIGHT_WRIST
                    "left_upper_arm" -> BloodPressureRecord.MEASUREMENT_LOCATION_LEFT_UPPER_ARM
                    "right_upper_arm" -> BloodPressureRecord.MEASUREMENT_LOCATION_RIGHT_UPPER_ARM
                    else -> BloodPressureRecord.MEASUREMENT_LOCATION_LEFT_WRIST
                }
                val meta = if (bp.source == "watch_d3") {
                    Metadata.autoRecorded(
                        device = device,
                        clientRecordId = "nyades_bp_${bp.tsMs}",
                        clientRecordVersion = ver,
                    )
                } else {
                    Metadata.manualEntry(
                        clientRecordId = "nyades_bp_${bp.tsMs}",
                        clientRecordVersion = ver,
                    )
                }
                records.add(
                    BloodPressureRecord(
                        time = inst,
                        zoneOffset = zoneOffsetAt(inst),
                        systolic = Pressure.millimetersOfMercury(bp.systolic.toDouble()),
                        diastolic = Pressure.millimetersOfMercury(bp.diastolic.toDouble()),
                        bodyPosition = pos,
                        measurementLocation = loc,
                        metadata = meta,
                    ),
                )
                cBp++
            }
        }

        // 4. Daily Steps, Calories, Distance
        val canWriteSteps = granted.contains(HealthPermission.getWritePermission(StepsRecord::class))
        val canWriteCal = granted.contains(HealthPermission.getWritePermission(TotalCaloriesBurnedRecord::class))
        val canWriteDist = granted.contains(HealthPermission.getWritePermission(DistanceRecord::class))
        if (canWriteSteps || canWriteCal || canWriteDist) {
            val now = Instant.now()
            for (d in db.recentDailyTotals(7)) {
                val date = runCatching { LocalDate.parse(d.dayYmd) }.getOrNull() ?: continue
                val st = date.atStartOfDay(zone).toInstant()
                val dayEnd = date.plusDays(1).atStartOfDay(zone).toInstant().minusSeconds(1)
                val en = if (dayEnd.isAfter(now)) now else dayEnd
                if (!en.isAfter(st)) continue
                if (canWriteSteps && d.steps > 0) {
                    records.add(
                        StepsRecord(
                            startTime = st,
                            startZoneOffset = zoneOffsetAt(st),
                            endTime = en,
                            endZoneOffset = zoneOffsetAt(en),
                            count = d.steps.toLong(),
                            metadata = Metadata.autoRecorded(
                                device = device,
                                clientRecordId = "nyades_steps_${d.dayYmd}",
                                clientRecordVersion = ver,
                            ),
                        ),
                    )
                    cActivity++
                }
                if (canWriteCal && d.calories > 0) {
                    records.add(
                        TotalCaloriesBurnedRecord(
                            startTime = st,
                            startZoneOffset = zoneOffsetAt(st),
                            endTime = en,
                            endZoneOffset = zoneOffsetAt(en),
                            energy = Energy.kilocalories(d.calories.toDouble()),
                            metadata = Metadata.autoRecorded(
                                device = device,
                                clientRecordId = "nyades_kcal_${d.dayYmd}",
                                clientRecordVersion = ver,
                            ),
                        ),
                    )
                }
                if (canWriteDist && d.distanceM > 0) {
                    records.add(
                        DistanceRecord(
                            startTime = st,
                            startZoneOffset = zoneOffsetAt(st),
                            endTime = en,
                            endZoneOffset = zoneOffsetAt(en),
                            distance = Length.meters(d.distanceM.toDouble()),
                            metadata = Metadata.autoRecorded(
                                device = device,
                                clientRecordId = "nyades_dist_${d.dayYmd}",
                                clientRecordVersion = ver,
                            ),
                        ),
                    )
                }
            }
        }

        // 5. Workouts
        val canWriteEx = granted.contains(HealthPermission.getWritePermission(ExerciseSessionRecord::class))
        if (canWriteEx) {
            for (w in db.recentWorkouts(20)) {
                val st = Instant.ofEpochSecond(w.startSecs)
                val en = Instant.ofEpochSecond(w.endSecs)
                if (!en.isAfter(st)) continue
                records.add(
                    ExerciseSessionRecord(
                        startTime = st,
                        startZoneOffset = zoneOffsetAt(st),
                        endTime = en,
                        endZoneOffset = zoneOffsetAt(en),
                        exerciseType = mapHuaweiSportToHealthConnect(w.sportType),
                        title = huaweiSportName(w.sportType),
                        metadata = Metadata.autoRecorded(
                            device = device,
                            clientRecordId = "nyades_workout_${w.startSecs}",
                            clientRecordVersion = ver,
                        ),
                    ),
                )
                cWorkouts++
            }
        }

        // Push in clean batches of 150 records
        var pushed = 0
        try {
            for (batch in records.chunked(150)) {
                client.insertRecords(batch)
                pushed += batch.size
            }
        } catch (e: Exception) {
            Log.e(TAG, "insertRecords failed: ${e.message}", e)
            return HealthSyncResult(false, "Health Connect write error: ${e.message}")
        }

        // 6. Optional Read-back of Blood Pressure from Google Fit / Health Connect (last 30d)
        if (granted.contains(HealthPermission.getReadPermission(BloodPressureRecord::class))) {
            runCatching {
                val now = Instant.now()
                val resp = client.readRecords(
                    ReadRecordsRequest(
                        recordType = BloodPressureRecord::class,
                        timeRangeFilter = TimeRangeFilter.between(now.minusSeconds(30L * 86_400L), now),
                    ),
                )
                for (r in resp.records) {
                    if (r.metadata.dataOrigin.packageName == context.packageName) continue
                    val sys = r.systolic.inMillimetersOfMercury.toInt()
                    val dia = r.diastolic.inMillimetersOfMercury.toInt()
                    if (sys in 60..250 && dia in 35..170) {
                        db.upsertBloodPressure(
                            BloodPressureRow(
                                tsMs = r.time.toEpochMilli(),
                                systolic = sys,
                                diastolic = dia,
                                pulse = null,
                                source = "health_connect",
                            ),
                        )
                        importedBp++
                    }
                }
            }
        }

        val parts = mutableListOf<String>()
        if (cSleep > 0) parts.add("$cSleep sleep")
        if (cHr > 0) parts.add("$cHr HR")
        if (cBp > 0) parts.add("$cBp BP")
        if (cSpo2 > 0) parts.add("$cSpo2 SpO2")
        if (cActivity > 0) parts.add("$cActivity activity")
        if (cWorkouts > 0) parts.add("$cWorkouts workouts")
        if (importedBp > 0) parts.add("+$importedBp BP imported")
        val summary = if (parts.isEmpty()) {
            "Up to date with Google Fit / Health Connect"
        } else {
            "Synced to Google Fit: ${parts.joinToString(" · ")}"
        }
        Log.i(TAG, summary)
        return HealthSyncResult(true, summary, pushedCount = pushed, importedBpCount = importedBp)
    }

    fun huaweiSportName(code: Int): String = when (code) {
        1, 258 -> "Outdoor Run"
        2, 257 -> "Outdoor Walk"
        3, 259 -> "Outdoor Cycle"
        4, 262 -> "Pool Swim"
        5 -> "Indoor Run"
        6 -> "Indoor Cycle"
        7 -> "Elliptical"
        8 -> "Rowing"
        9 -> "Hiking"
        10 -> "Yoga"
        else -> "Workout"
    }

    private fun mapHuaweiSportToHealthConnect(code: Int): Int = when (code) {
        1, 258 -> ExerciseSessionRecord.EXERCISE_TYPE_RUNNING
        2, 257 -> ExerciseSessionRecord.EXERCISE_TYPE_WALKING
        3, 259 -> ExerciseSessionRecord.EXERCISE_TYPE_BIKING
        4, 262 -> ExerciseSessionRecord.EXERCISE_TYPE_SWIMMING_POOL
        5 -> ExerciseSessionRecord.EXERCISE_TYPE_RUNNING_TREADMILL
        6 -> ExerciseSessionRecord.EXERCISE_TYPE_BIKING_STATIONARY
        7 -> ExerciseSessionRecord.EXERCISE_TYPE_ELLIPTICAL
        8 -> ExerciseSessionRecord.EXERCISE_TYPE_ROWING_MACHINE
        9 -> ExerciseSessionRecord.EXERCISE_TYPE_HIKING
        10 -> ExerciseSessionRecord.EXERCISE_TYPE_YOGA
        else -> ExerciseSessionRecord.EXERCISE_TYPE_OTHER_WORKOUT
    }
}
