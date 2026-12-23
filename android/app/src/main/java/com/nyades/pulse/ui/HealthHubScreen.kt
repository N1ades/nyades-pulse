package com.nyades.pulse.ui

import android.content.Intent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.DirectionsRun
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Bloodtype
import androidx.compose.material.icons.rounded.ChevronLeft
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.CloudDone
import androidx.compose.material.icons.rounded.CloudSync
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.MonitorHeart
import androidx.compose.material.icons.rounded.Psychology
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Route
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Thermostat
import androidx.compose.material.icons.rounded.WaterDrop
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.nyades.pulse.data.ArchivePointRow
import com.nyades.pulse.data.BloodPressureRow
import com.nyades.pulse.data.EcgRow
import com.nyades.pulse.data.GpsPointRow
import com.nyades.pulse.data.SleepSessionRow
import com.nyades.pulse.data.StressRow
import com.nyades.pulse.data.WorkoutRow
import com.nyades.pulse.health.HealthConnectManager
import com.nyades.pulse.service.PulseController
import com.nyades.pulse.service.PulseUiState
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

private val DeepColor = Color(0xFF8B5CF6)
private val LightColor = Color(0xFF38BDF8)
private val RemColor = Color(0xFF34D399)
private val AwakeColor = Color(0xFFFBBF24)
private val NapColor = Color(0xFFF472B6)

@Composable
fun HealthHubScreen(
    state: PulseUiState,
    s: Strings,
    onRequestHealthPermissions: () -> Unit,
    onExportCsv: () -> Unit,
    onShareIntent: (Intent, String) -> Unit,
) {
    // 0=Overview, 1=Heart/ECG, 2=Sleep, 3=BP/ABPM, 4=Stress/Vitals, 5=Google Fit
    var section by rememberSaveable { mutableIntStateOf(0) }
    var showBpDialog by remember { mutableStateOf(false) }
    var selectedWorkout by remember { mutableStateOf<WorkoutRow?>(null) }

    val sections = listOf(
        s.secOverview,
        s.secHeart,
        s.secSleep,
        s.secBp,
        s.secVitals,
        s.secFit,
    )

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Horizontal Glass Section Switcher
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            sections.forEachIndexed { idx, label ->
                FilterChip(
                    selected = section == idx,
                    onClick = { section = idx },
                    label = { Text(label, fontSize = 12.sp, fontWeight = if (section == idx) FontWeight.Bold else FontWeight.Medium) },
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = PulseColors.CyanSoft,
                        selectedLabelColor = PulseColors.Cyan,
                    ),
                )
            }
        }

        // Top Sync & Google Fit Strip (always accessible in Overview)
        if (section == 0) {
            SyncAndFitBannerCard(state, s, onRequestHealthPermissions)
            ReadinessHeroCard(state, s, onNavigate = { section = it })
        }

        if (section == 0 || section == 1) {
            HeartRateCard(state, s, onExportCsv)
            EcgWaveformCard(state, s, onShareIntent)
        }

        if (section == 0 || section == 2) {
            SleepTruSleepCard(state, s)
        }

        if (section == 0 || section == 3) {
            BloodPressureCard(state, s, onLogClick = { showBpDialog = true })
        }

        if (section == 0 || section == 4) {
            StressCard(state, s)
            Spo2AndSkinTempCard(state, s)
            ActivityAndWorkoutsCard(state, s, onSelectWorkout = { selectedWorkout = it })
        }

        if (section == 0 || section == 5) {
            GoogleFitDetailCard(state, s, onRequestHealthPermissions, onExportCsv)
        }

        Spacer(Modifier.height(24.dp))
    }

    if (showBpDialog) {
        LogBloodPressureDialog(
            s = s,
            defaultPulse = state.bpm.takeIf { it in 35..200 } ?: state.rhr,
            onDismiss = { showBpDialog = false },
            onSave = { sys, dia, pulse, posture, loc, irr, note ->
                PulseController.logBloodPressure(sys, dia, pulse, posture, loc, irr, note)
                showBpDialog = false
            },
        )
    }

    selectedWorkout?.let { w ->
        WorkoutDetailDialog(
            workout = w,
            s = s,
            onDismiss = { selectedWorkout = null },
            onShareGpx = {
                PulseController.exportWorkoutGpxShareIntent(w)?.let { intent ->
                    onShareIntent(intent, "Share GPX Route")
                }
            },
        )
    }
}

// ============================================================================
// 1. Watch Sync + Google Fit Quick Strip
// ============================================================================

@Composable
private fun SyncAndFitBannerCard(
    state: PulseUiState,
    s: Strings,
    onRequestHealthPermissions: () -> Unit,
) {
    val hc = state.healthConnect
    val hcReady = hc.available && hc.grantedCount > 0
    GlassCard(accentBorder = state.watchConnected || hcReady) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(
                    text = state.watchModel.ifBlank { state.config.watchName.ifBlank { "Huawei Watch D3" } },
                    color = PulseColors.TextPrimary,
                    fontWeight = FontWeight.Bold,
                    fontSize = 15.sp,
                )
                Text(
                    text = buildString {
                        append(
                            when {
                                state.bridgeClientIp != null -> "PC Bridge Active"
                                state.watchConnected -> if (s.ru) "Часы подключены" else "Watch Connected"
                                state.bleConnected -> "BLE 0x180D Live"
                                else -> if (s.ru) "Офлайн · локальная база" else "Offline · Local Cache"
                            },
                        )
                        state.battery?.let { append(" · $it%") }
                    },
                    color = if (state.watchConnected) PulseColors.Emerald else PulseColors.TextSecondary,
                    fontSize = 12.sp,
                )
            }
            Button(
                onClick = { PulseController.syncHealth() },
                enabled = (state.watchConnected || state.bridgeClientIp != null) && !state.watchSyncing,
                colors = ButtonDefaults.buttonColors(
                    containerColor = PulseColors.Cyan,
                    contentColor = Color(0xFF04131E),
                ),
                shape = RoundedCornerShape(12.dp),
            ) {
                if (state.watchSyncing) {
                    CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp, color = Color(0xFF04131E))
                } else {
                    Icon(Icons.Rounded.Refresh, null, Modifier.size(16.dp))
                }
                Spacer(Modifier.width(5.dp))
                Text(if (state.watchSyncing) s.syncing else s.syncWatchNow, fontSize = 12.sp, fontWeight = FontWeight.Bold)
            }
        }

        Spacer(Modifier.height(10.dp))

        // Google Fit / Health Connect quick bar
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(14.dp))
                .background(if (hcReady) PulseColors.EmeraldSoft else Color(0x660A101E))
                .border(
                    1.dp,
                    if (hcReady) PulseColors.Emerald.copy(alpha = 0.45f) else PulseColors.GlassRim,
                    RoundedCornerShape(14.dp),
                )
                .padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    if (hcReady) Icons.Rounded.CloudDone else Icons.Rounded.CloudSync,
                    null,
                    tint = if (hcReady) PulseColors.Emerald else PulseColors.Cyan,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.width(8.dp))
                Column {
                    Text(
                        "Google Fit · Health Connect",
                        color = PulseColors.TextPrimary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        text = state.config.lastHcSyncSummary.ifBlank { hc.statusText },
                        color = PulseColors.TextSecondary,
                        fontSize = 11.sp,
                        maxLines = 1,
                    )
                }
            }
            if (!hcReady) {
                TextButton(onClick = onRequestHealthPermissions) {
                    Text(if (s.ru) "Подключить" else "Connect", color = PulseColors.Cyan, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                }
            } else {
                TextButton(
                    onClick = { PulseController.syncToHealthConnect() },
                    enabled = !state.healthSyncing,
                ) {
                    Text(
                        if (state.healthSyncing) "…" else (if (s.ru) "В Fit" else "Sync"),
                        color = PulseColors.Emerald,
                        fontWeight = FontWeight.Bold,
                        fontSize = 12.sp,
                    )
                }
            }
        }
    }
}

// ============================================================================
// 2. Daily Readiness & 4-Vital Glance Hero
// ============================================================================

@Composable
private fun ReadinessHeroCard(
    state: PulseUiState,
    s: Strings,
    onNavigate: (Int) -> Unit,
) {
    val latestSleep = state.sleepSessions.firstOrNull()
    val latestBp = state.bloodPressures.firstOrNull()
    val latestStress = state.stressRecords.lastOrNull()
    val latestArchiveHr = state.archivePoints.lastOrNull { it.bpm != null }?.bpm
    val displayBpm = state.bpm.takeIf { it > 0 } ?: latestArchiveHr

    val readiness = computeReadinessScore(state, latestSleep, latestStress)
    val ringColor = when {
        readiness >= 80 -> PulseColors.Emerald
        readiness >= 60 -> PulseColors.Cyan
        readiness >= 40 -> PulseColors.Amber
        else -> PulseColors.Rose
    }

    GlassCard {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            ScoreRing(
                score = readiness,
                color = ringColor,
                label = if (s.ru) "Индекс" else "Score",
                sizeDp = 82,
            )
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(s.readinessTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 16.sp)
                Text(
                    text = when {
                        readiness >= 80 -> if (s.ru) "Отличное восстановление и ритм" else "Strong recovery & balanced vitals"
                        readiness >= 60 -> if (s.ru) "Хороший тонус на сегодня" else "Steady baseline for today"
                        else -> if (s.ru) "Синхронизируйте часы для полного отчёта" else "Sync Watch D3 for full readiness"
                    },
                    color = PulseColors.TextSecondary,
                    fontSize = 12.sp,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    state.spo2?.let { StatusPill("SpO2 $it%", PulseColors.Cyan) }
                    state.rhr?.let { StatusPill("RHR $it", PulseColors.Rose) }
                }
            }
        }

        Spacer(Modifier.height(12.dp))

        // 2x2 Quick Interactive Vital Tiles
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            QuickVitalTile(
                modifier = Modifier.weight(1f),
                title = s.secHeart,
                value = displayBpm?.let { "$it BPM" } ?: "--",
                sub = state.hrvMs?.let { "HRV ${it.toInt()} ms" } ?: latestSleep?.avgHrv?.let { "HRV $it ms" } ?: state.hrZone,
                accent = PulseColors.Rose,
                onClick = { onNavigate(1) },
            )
            QuickVitalTile(
                modifier = Modifier.weight(1f),
                title = s.secSleep,
                value = latestSleep?.let { formatMinutes(it.totalSleepMin) } ?: "--",
                sub = latestSleep?.score?.let { "${s.sleepScoreShort}: $it" } ?: (if (s.ru) "Нет данных" else "No nights"),
                accent = DeepColor,
                onClick = { onNavigate(2) },
            )
        }
        Spacer(Modifier.height(10.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            QuickVitalTile(
                modifier = Modifier.weight(1f),
                title = s.secBp,
                value = latestBp?.let { "${it.systolic}/${it.diastolic}" } ?: "--/--",
                sub = latestBp?.let { s.bpCategory(it.systolic, it.diastolic).first } ?: "mmHg",
                accent = PulseColors.Emerald,
                onClick = { onNavigate(3) },
            )
            QuickVitalTile(
                modifier = Modifier.weight(1f),
                title = s.secVitals,
                value = latestStress?.let { "${it.score}" } ?: "--",
                sub = latestStress?.let { s.stressLevelLabel(it.level) } ?: (if (s.ru) "Нет замеров" else "No data"),
                accent = PulseColors.Amber,
                onClick = { onNavigate(4) },
            )
        }
    }
}

private fun computeReadinessScore(
    state: PulseUiState,
    sleep: SleepSessionRow?,
    stress: StressRow?,
): Int {
    var total = 0
    var weight = 0
    sleep?.score?.let {
        total += it * 45
        weight += 45
    }
    stress?.score?.let { sc ->
        val inv = (100 - sc).coerceIn(20, 100)
        total += inv * 25
        weight += 25
    }
    state.steps?.let { st ->
        val goal = state.config.watchStepGoal.coerceAtLeast(1000)
        val pct = ((st.toFloat() / goal) * 100f).toInt().coerceIn(25, 100)
        total += pct * 15
        weight += 15
    }
    state.spo2?.let { sp ->
        val sc = ((sp - 85) * 7).coerceIn(30, 100)
        total += sc * 15
        weight += 15
    }
    return if (weight > 0) (total / weight).coerceIn(1, 100) else 72
}

@Composable
private fun QuickVitalTile(
    modifier: Modifier,
    title: String,
    value: String,
    sub: String,
    accent: Color,
    onClick: () -> Unit,
) {
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(16.dp))
            .background(Color(0x700B1120))
            .border(1.dp, accent.copy(alpha = 0.30f), RoundedCornerShape(16.dp))
            .clickable(onClick = onClick)
            .padding(12.dp),
    ) {
        Text(title, color = accent, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(3.dp))
        Text(value, color = PulseColors.TextPrimary, fontSize = 19.sp, fontWeight = FontWeight.Bold)
        Text(sub, color = PulseColors.TextMuted, fontSize = 11.sp, maxLines = 1)
    }
}

// ============================================================================
// 3. Heart Rate + 24h Continuous Watch Archive Card
// ============================================================================

@Composable
private fun HeartRateCard(
    state: PulseUiState,
    s: Strings,
    onExportCsv: () -> Unit,
) {
    val archiveBpms = remember(state.archivePoints) {
        state.archivePoints.mapNotNull { it.bpm }
    }
    val useLive = state.hrHistory.size >= 2
    val chartPoints = if (useLive) state.hrHistory else archiveBpms.takeLast(96)
    val heroBpm = state.bpm.takeIf { it > 0 } ?: archiveBpms.lastOrNull() ?: 0
    val minB = state.minBpm.takeIf { it > 0 } ?: archiveBpms.minOrNull() ?: 0
    val maxB = state.maxBpm.takeIf { it > 0 } ?: archiveBpms.maxOrNull() ?: 0
    val avgB = state.avgBpm.takeIf { it > 0 } ?: archiveBpms.takeIf { it.isNotEmpty() }?.average()?.toInt() ?: 0

    GlassCard(accentBorder = state.hrLive || state.heartSpikeActive) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    modifier = Modifier
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(PulseColors.RoseSoft),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Rounded.Favorite, null, tint = PulseColors.Rose, modifier = Modifier.size(20.dp))
                }
                Spacer(Modifier.width(10.dp))
                Column {
                    Text(s.heartTitle, color = PulseColors.TextSecondary, fontSize = 12.sp)
                    Row(verticalAlignment = Alignment.Bottom) {
                        Text(
                            text = if (heroBpm > 0) "$heroBpm" else "--",
                            color = PulseColors.TextPrimary,
                            fontSize = 40.sp,
                            fontWeight = FontWeight.Bold,
                            letterSpacing = (-1).sp,
                        )
                        Spacer(Modifier.width(5.dp))
                        Text("BPM", color = PulseColors.Rose, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(bottom = 7.dp))
                    }
                }
            }
            Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(5.dp)) {
                StatusPill(
                    text = if (useLive) "LIVE · ${state.hrZone}" else s.heart24h,
                    color = if (useLive) PulseColors.Rose else PulseColors.Cyan,
                )
                if (state.heartSpikeActive) {
                    StatusPill("Spike ${(state.heartSpike * 100).toInt()}%", PulseColors.Rose)
                }
            }
        }

        Spacer(Modifier.height(12.dp))
        SmoothLineChart(
            values = chartPoints.map { it.toFloat() },
            color = if (state.heartSpikeActive) PulseColors.Rose else if (useLive) PulseColors.Rose else PulseColors.Cyan,
            emptyText = if (s.ru) "Ожидание потока пульса или синхронизации часов…" else "Waiting for live HR or 24h watch archive…",
            heightDp = 104,
        )
        Spacer(Modifier.height(12.dp))

        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            CompactStat("Min", if (minB > 0) "$minB" else "--")
            CompactStat("Avg", if (avgB > 0) "$avgB" else "--")
            CompactStat("Max", if (maxB > 0) "$maxB" else "--")
            CompactStat(s.restingHr, state.rhr?.toString() ?: "--")
            CompactStat("HRV", state.hrvMs?.let { "${it.toInt()}ms" } ?: state.sleepSessions.firstOrNull()?.avgHrv?.let { "${it}ms" } ?: "--")
        }

        Spacer(Modifier.height(10.dp))
        ToggleRow(
            label = s.liveHr,
            subtitle = s.liveHrSub,
            checked = state.config.liveHrEnabled,
            onCheckedChange = { PulseController.setLiveHr(it) },
        )
        ToggleRow(
            label = s.activeRri,
            subtitle = s.activeRriSub,
            checked = state.config.liveHrActiveRri && state.config.liveHrEnabled,
            enabled = state.config.liveHrEnabled,
            onCheckedChange = { PulseController.setLiveHr(true, it) },
        )
        Spacer(Modifier.height(6.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(
                onClick = onExportCsv,
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(12.dp),
            ) {
                Icon(Icons.Rounded.Download, null, Modifier.size(16.dp), tint = PulseColors.Cyan)
                Spacer(Modifier.width(5.dp))
                Text(s.exportCsv, color = PulseColors.TextPrimary, fontSize = 12.sp)
            }
            OutlinedButton(
                onClick = { PulseController.resetHrSession() },
                shape = RoundedCornerShape(12.dp),
            ) { Text(s.resetSession, color = PulseColors.TextSecondary, fontSize = 12.sp) }
        }
    }
}

// ============================================================================
// 4. TruSleep™ Hypnogram & Sleep Stages Card
// ============================================================================

@Composable
private fun SleepTruSleepCard(state: PulseUiState, s: Strings) {
    val nights = state.sleepSessions
    var idx by remember(nights.size) { mutableIntStateOf(0) }
    val night = nights.getOrNull(idx.coerceIn(0, (nights.size - 1).coerceAtLeast(0)))

    GlassCard(accentBorder = night != null) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    modifier = Modifier
                        .size(34.dp)
                        .clip(CircleShape)
                        .background(DeepColor.copy(alpha = 0.22f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Rounded.Bedtime, null, tint = DeepColor, modifier = Modifier.size(19.dp))
                }
                Spacer(Modifier.width(8.dp))
                Text(s.sleepTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
            }
            if (nights.isNotEmpty()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(
                        onClick = { if (idx + 1 < nights.size) idx++ },
                        enabled = idx + 1 < nights.size,
                        modifier = Modifier.size(30.dp),
                    ) {
                        Icon(Icons.Rounded.ChevronLeft, null, tint = if (idx + 1 < nights.size) PulseColors.Cyan else PulseColors.TextMuted)
                    }
                    Text(
                        formatDateShort(night!!.endSecs * 1000L),
                        color = PulseColors.Cyan,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    IconButton(
                        onClick = { if (idx > 0) idx-- },
                        enabled = idx > 0,
                        modifier = Modifier.size(30.dp),
                    ) {
                        Icon(Icons.Rounded.ChevronRight, null, tint = if (idx > 0) PulseColors.Cyan else PulseColors.TextMuted)
                    }
                }
            }
        }

        Spacer(Modifier.height(10.dp))

        if (night == null) {
            Text(s.noSleepYet, color = PulseColors.TextMuted, fontSize = 12.sp, lineHeight = 18.sp)
        } else {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                ScoreRing(
                    score = night.score ?: 80,
                    color = DeepColor,
                    label = s.sleepScoreShort,
                    sizeDp = 84,
                )
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        formatMinutes(night.totalSleepMin),
                        color = PulseColors.TextPrimary,
                        fontSize = 28.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        "${formatTimeShort(night.startSecs * 1000L)} → ${formatTimeShort(night.endSecs * 1000L)}",
                        color = PulseColors.TextSecondary,
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        night.efficiency?.let { StatusPill("${s.sleepEfficiency} $it%", RemColor) }
                        night.wakeCount?.let { StatusPill("${s.stageAwake} ×$it", AwakeColor) }
                    }
                }
            }

            Spacer(Modifier.height(12.dp))

            // Real Canvas Hypnogram Timeline Bar
            SleepHypnogramBar(night)

            Spacer(Modifier.height(10.dp))

            // 4-Stage Breakdown Row
            val denom = (night.deepMin + night.lightMin + night.remMin + night.awakeMin).coerceAtLeast(1)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                StageChip(Modifier.weight(1f), s.stageDeep, formatMinutes(night.deepMin), "${night.deepMin * 100 / denom}%", DeepColor)
                StageChip(Modifier.weight(1f), s.stageLight, formatMinutes(night.lightMin), "${night.lightMin * 100 / denom}%", LightColor)
                StageChip(Modifier.weight(1f), s.stageRem, formatMinutes(night.remMin), "${night.remMin * 100 / denom}%", RemColor)
                StageChip(Modifier.weight(1f), s.stageAwake, formatMinutes(night.awakeMin), "${night.awakeMin * 100 / denom}%", AwakeColor)
            }

            Spacer(Modifier.height(10.dp))

            // Nightly Vitals Strip
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                CompactStat("Avg HR", night.avgHr?.let { "$it bpm" } ?: "--")
                CompactStat("HRV", night.avgHrv?.let { "$it ms" } ?: "--")
                CompactStat(s.breathRate, night.avgBreathRate?.let { "$it /m" } ?: "--")
                CompactStat("SpO2", night.avgSpo2?.let { "$it%" } ?: "--")
                night.rdi?.let { CompactStat("RDI", "%.1f".format(Locale.US, it)) }
            }
        }
    }
}

@Composable
private fun SleepHypnogramBar(night: SleepSessionRow) {
    val totalSpan = (night.endSecs - night.startSecs).coerceAtLeast(60L).toFloat()
    Column {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(64.dp)
                .clip(RoundedCornerShape(14.dp))
                .background(Color(0x66060A12))
                .border(1.dp, Color(0x1EFFFFFF), RoundedCornerShape(14.dp))
                .padding(horizontal = 6.dp, vertical = 8.dp),
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                if (night.stages.isEmpty()) {
                    // Fallback proportional bar
                    val d = (night.deepMin + night.lightMin + night.remMin + night.awakeMin).coerceAtLeast(1).toFloat()
                    var x = 0f
                    listOf(
                        night.deepMin to DeepColor,
                        night.lightMin to LightColor,
                        night.remMin to RemColor,
                        night.awakeMin to AwakeColor,
                    ).forEach { (mins, c) ->
                        val w = (mins / d) * size.width
                        if (w > 0f) {
                            drawRoundRect(c, Offset(x, size.height * 0.25f), Size(w, size.height * 0.5f), CornerRadius(6f, 6f))
                            x += w
                        }
                    }
                } else {
                    // 4-lane hypnogram (top=Awake, REM, Light, bottom=Deep)
                    val laneH = size.height / 4f
                    for (seg in night.stages) {
                        val x0 = ((seg.startSecs - night.startSecs) / totalSpan).coerceIn(0f, 1f) * size.width
                        val x1 = ((seg.endSecs - night.startSecs) / totalSpan).coerceIn(0f, 1f) * size.width
                        val w = (x1 - x0).coerceAtLeast(2.2f)
                        val (lane, col) = when (seg.stage) {
                            4 -> 0 to AwakeColor
                            3 -> 1 to RemColor
                            1 -> 2 to LightColor
                            2 -> 3 to DeepColor
                            else -> 2 to NapColor
                        }
                        val y = lane * laneH + 2f
                        drawRoundRect(
                            color = col,
                            topLeft = Offset(x0, y),
                            size = Size(w, (laneH - 4f).coerceAtLeast(6f)),
                            cornerRadius = CornerRadius(4f, 4f),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun StageChip(modifier: Modifier, label: String, dur: String, pct: String, color: Color) {
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(12.dp))
            .background(color.copy(alpha = 0.12f))
            .border(1.dp, color.copy(alpha = 0.35f), RoundedCornerShape(12.dp))
            .padding(horizontal = 6.dp, vertical = 7.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(label, color = color, fontSize = 10.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        Text(dur, color = PulseColors.TextPrimary, fontSize = 12.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        Text(pct, color = PulseColors.TextMuted, fontSize = 10.sp)
    }
}

// ============================================================================
// 5. Blood Pressure (Watch D3 Cuff + Manual Log + Google Fit Sync)
// ============================================================================

@Composable
private fun BloodPressureCard(
    state: PulseUiState,
    s: Strings,
    onLogClick: () -> Unit,
) {
    val list = state.bloodPressures
    val latest = list.firstOrNull()

    GlassCard(accentBorder = latest != null) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.weight(1f)) {
                Box(
                    modifier = Modifier
                        .size(34.dp)
                        .clip(CircleShape)
                        .background(PulseColors.EmeraldSoft),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Rounded.Bloodtype, null, tint = PulseColors.Emerald, modifier = Modifier.size(19.dp))
                }
                Spacer(Modifier.width(8.dp))
                Text(s.bpTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp, maxLines = 1)
            }
            Button(
                onClick = onLogClick,
                colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Emerald, contentColor = Color(0xFF04131E)),
                shape = RoundedCornerShape(12.dp),
            ) {
                Icon(Icons.Rounded.Add, null, Modifier.size(16.dp))
                Spacer(Modifier.width(3.dp))
                Text(s.bpLogBtn.removePrefix("+ "), fontSize = 12.sp, fontWeight = FontWeight.Bold)
            }
        }

        Spacer(Modifier.height(10.dp))

        if (latest == null) {
            Text(s.bpEmpty, color = PulseColors.TextMuted, fontSize = 12.sp, lineHeight = 18.sp)
        } else {
            val (catLabel, catHex) = s.bpCategory(latest.systolic, latest.diastolic)
            val catColor = Color(catHex)
            val mapVal = ((latest.systolic + 2 * latest.diastolic) / 3)

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column {
                    Row(verticalAlignment = Alignment.Bottom) {
                        Text(
                            "${latest.systolic}/${latest.diastolic}",
                            color = PulseColors.TextPrimary,
                            fontSize = 36.sp,
                            fontWeight = FontWeight.Bold,
                            letterSpacing = (-1).sp,
                        )
                        Spacer(Modifier.width(6.dp))
                        Text("mmHg", color = PulseColors.TextSecondary, fontSize = 12.sp, modifier = Modifier.padding(bottom = 7.dp))
                    }
                    Text(
                        buildString {
                            append(formatDateTimeShort(latest.tsMs))
                            latest.pulse?.let { append(" · ♥ $it") }
                            append(" · MAP $mapVal")
                        },
                        color = PulseColors.TextMuted,
                        fontSize = 11.sp,
                    )
                }
                StatusPill(catLabel, catColor)
            }

            if (list.size >= 2) {
                Spacer(Modifier.height(10.dp))
                BloodPressureTrendChart(list.take(20).reversed())
                Spacer(Modifier.height(8.dp))
                AbpmSummaryStrip(list, s)
            }

            Spacer(Modifier.height(10.dp))
            list.take(5).forEach { bp ->
                val (cLbl, cHex) = s.bpCategory(bp.systolic, bp.diastolic)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 3.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(Color(0x550A101E))
                        .padding(horizontal = 10.dp, vertical = 7.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("${bp.systolic}/${bp.diastolic} mmHg", color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                            bp.pulse?.let { Text("♥ $it", color = PulseColors.Rose, fontSize = 12.sp) }
                            StatusPill(cLbl, Color(cHex))
                        }
                        Text(
                            "${formatDateTimeShort(bp.tsMs)} · ${bp.source}" + if (bp.note.isNotBlank()) " · ${bp.note}" else "",
                            color = PulseColors.TextMuted,
                            fontSize = 10.sp,
                        )
                    }
                    IconButton(onClick = { PulseController.deleteBloodPressure(bp.tsMs) }, modifier = Modifier.size(28.dp)) {
                        Icon(Icons.Rounded.Delete, "Delete", tint = PulseColors.TextMuted, modifier = Modifier.size(16.dp))
                    }
                }
            }
        }
    }
}

@Composable
private fun BloodPressureTrendChart(rows: List<BloodPressureRow>) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(92.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(Color(0x55060A12))
            .border(1.dp, Color(0x18FFFFFF), RoundedCornerShape(14.dp))
            .padding(8.dp),
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            val minV = 50f
            val maxV = (rows.maxOf { it.systolic }.coerceAtLeast(145) + 10).toFloat()
            val span = (maxV - minV).coerceAtLeast(40f)
            val stepX = size.width / (rows.size - 1).coerceAtLeast(1)

            // Normal band (80..120 mmHg) subtle emerald tint
            val y120 = size.height - ((120f - minV) / span) * size.height
            val y80 = size.height - ((80f - minV) / span) * size.height
            drawRect(
                color = PulseColors.Emerald.copy(alpha = 0.08f),
                topLeft = Offset(0f, y120),
                size = Size(size.width, (y80 - y120).coerceAtLeast(4f)),
            )

            val sysPath = Path()
            val diaPath = Path()
            rows.forEachIndexed { idx, r ->
                val x = idx * stepX
                val ys = size.height - ((r.systolic - minV) / span) * size.height
                val yd = size.height - ((r.diastolic - minV) / span) * size.height
                if (idx == 0) {
                    sysPath.moveTo(x, ys)
                    diaPath.moveTo(x, yd)
                } else {
                    sysPath.lineTo(x, ys)
                    diaPath.lineTo(x, yd)
                }
                drawCircle(PulseColors.Rose, 3.8f, Offset(x, ys))
                drawCircle(PulseColors.Cyan, 3.8f, Offset(x, yd))
            }
            drawPath(sysPath, PulseColors.Rose, style = Stroke(2.6f, cap = StrokeCap.Round))
            drawPath(diaPath, PulseColors.Cyan, style = Stroke(2.6f, cap = StrokeCap.Round))
        }
    }
}

@Composable
private fun LogBloodPressureDialog(
    s: Strings,
    defaultPulse: Int?,
    onDismiss: () -> Unit,
    onSave: (Int, Int, Int?, String, String, Boolean, String) -> Unit,
) {
    var sysTxt by remember { mutableStateOf("120") }
    var diaTxt by remember { mutableStateOf("80") }
    var pulseTxt by remember { mutableStateOf(defaultPulse?.toString() ?: "72") }
    var posture by remember { mutableStateOf("sitting") }
    var location by remember { mutableStateOf("left_wrist") }
    var note by remember { mutableStateOf("") }

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = PulseColors.GlassElevated,
        title = { Text(s.bpDialogTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = sysTxt,
                        onValueChange = { sysTxt = it.filter(Char::isDigit).take(3) },
                        label = { Text("SYS") },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedTextField(
                        value = diaTxt,
                        onValueChange = { diaTxt = it.filter(Char::isDigit).take(3) },
                        label = { Text("DIA") },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedTextField(
                        value = pulseTxt,
                        onValueChange = { pulseTxt = it.filter(Char::isDigit).take(3) },
                        label = { Text("BPM") },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("sitting" to (if (s.ru) "Сидя" else "Sitting"), "lying" to (if (s.ru) "Лёжа" else "Lying"), "standing" to (if (s.ru) "Стоя" else "Standing")).forEach { (id, lbl) ->
                        FilterChip(
                            selected = posture == id,
                            onClick = { posture = id },
                            label = { Text(lbl, fontSize = 11.sp) },
                        )
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("left_wrist" to (if (s.ru) "Лев. запястье" else "Left Wrist"), "right_wrist" to (if (s.ru) "Прав. запястье" else "Right Wrist")).forEach { (id, lbl) ->
                        FilterChip(
                            selected = location == id,
                            onClick = { location = id },
                            label = { Text(lbl, fontSize = 11.sp) },
                        )
                    }
                }
                OutlinedTextField(
                    value = note,
                    onValueChange = { note = it.take(60) },
                    label = { Text(s.bpNote) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    val sys = sysTxt.toIntOrNull() ?: return@Button
                    val dia = diaTxt.toIntOrNull() ?: return@Button
                    val pulse = pulseTxt.toIntOrNull()
                    onSave(sys, dia, pulse, posture, location, false, note)
                },
                colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Emerald, contentColor = Color(0xFF04131E)),
            ) { Text(s.bpSave, fontWeight = FontWeight.Bold) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(s.cancel, color = PulseColors.TextSecondary) }
        },
    )
}

// ============================================================================
// 6. Stress (48h Real rrisqi_data.bin), SpO2, Skin Temp & Activity/Workouts
// ============================================================================

@Composable
private fun StressCard(state: PulseUiState, s: Strings) {
    val rows = state.stressRecords
    val latest = rows.lastOrNull()
    val avg = rows.takeIf { it.isNotEmpty() }?.map { it.score }?.average()?.toInt()
    val minS = rows.minOfOrNull { it.score }
    val maxS = rows.maxOfOrNull { it.score }

    GlassCard {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    modifier = Modifier
                        .size(34.dp)
                        .clip(CircleShape)
                        .background(PulseColors.Amber.copy(alpha = 0.2f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Rounded.Psychology, null, tint = PulseColors.Amber, modifier = Modifier.size(19.dp))
                }
                Spacer(Modifier.width(8.dp))
                Text(s.stressTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
            }
            if (latest != null) {
                val lvlColor = stressColor(latest.level)
                StatusPill("${latest.score} · ${s.stressLevelLabel(latest.level)}", lvlColor)
            }
        }
        Spacer(Modifier.height(10.dp))
        if (rows.isEmpty()) {
            Text(
                if (s.ru) "Синхронизируйте Watch D3, чтобы загрузить 48-часовой график стресса." else "Sync Watch D3 to load 48h continuous stress readings.",
                color = PulseColors.TextMuted,
                fontSize = 12.sp,
            )
        } else {
            val tail = rows.takeLast(64)
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(84.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(Color(0x55060A12))
                    .border(1.dp, Color(0x18FFFFFF), RoundedCornerShape(14.dp))
                    .padding(horizontal = 8.dp, vertical = 8.dp),
            ) {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val gap = 2.5f
                    val barW = ((size.width - gap * (tail.size - 1)) / tail.size.coerceAtLeast(1)).coerceAtLeast(2f)
                    tail.forEachIndexed { idx, r ->
                        val h = (r.score / 100f).coerceIn(0.08f, 1f) * size.height
                        val x = idx * (barW + gap)
                        drawRoundRect(
                            color = stressColor(r.level),
                            topLeft = Offset(x, size.height - h),
                            size = Size(barW, h),
                            cornerRadius = CornerRadius(3f, 3f),
                        )
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                CompactStat("Min", minS?.toString() ?: "--")
                CompactStat("Avg", avg?.toString() ?: "--")
                CompactStat("Max", maxS?.toString() ?: "--")
                CompactStat(if (s.ru) "Замеров" else "Points", "${rows.size}")
            }
        }
    }
}

private fun stressColor(level: Int): Color = when (level) {
    1 -> PulseColors.Cyan
    2 -> PulseColors.Emerald
    3 -> PulseColors.Amber
    else -> PulseColors.Rose
}

@Composable
private fun Spo2AndSkinTempCard(state: PulseUiState, s: Strings) {
    val spo2Pts = remember(state.archivePoints) { state.archivePoints.mapNotNull { it.spo2 } }
    val latestSpo2 = state.spo2 ?: spo2Pts.lastOrNull()
    val latestTemp = state.skinTemps.firstOrNull()
    val latestHrv = state.hrvRecords.firstOrNull()
    val latestEmo = state.emotionRecords.firstOrNull()
    val latestApnea = state.apneaRecords.firstOrNull()

    GlassCard {
        Text(s.spo2TempTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
        Spacer(Modifier.height(10.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Column(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(16.dp))
                    .background(Color(0x660B1120))
                    .border(1.dp, PulseColors.Cyan.copy(alpha = 0.3f), RoundedCornerShape(16.dp))
                    .padding(12.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.WaterDrop, null, tint = PulseColors.Cyan, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("SpO2", color = PulseColors.Cyan, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                }
                Spacer(Modifier.height(4.dp))
                Text(latestSpo2?.let { "$it%" } ?: "--", color = PulseColors.TextPrimary, fontSize = 24.sp, fontWeight = FontWeight.Bold)
                Text(
                    if (spo2Pts.isNotEmpty()) "${spo2Pts.min()}% – ${spo2Pts.max()}%" else "24h Watch D3",
                    color = PulseColors.TextMuted,
                    fontSize = 11.sp,
                )
            }
            Column(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(16.dp))
                    .background(Color(0x660B1120))
                    .border(1.dp, PulseColors.Amber.copy(alpha = 0.3f), RoundedCornerShape(16.dp))
                    .padding(12.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.Thermostat, null, tint = PulseColors.Amber, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text(if (s.ru) "Темп. кожи" else "Skin Temp", color = PulseColors.Amber, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                }
                Spacer(Modifier.height(4.dp))
                Text(
                    latestTemp?.let { "%.1f°C".format(Locale.US, it.tempC) } ?: "--",
                    color = PulseColors.TextPrimary,
                    fontSize = 24.sp,
                    fontWeight = FontWeight.Bold,
                )
                Text(
                    latestTemp?.let { formatDateTimeShort(it.tsMs) } ?: (if (s.ru) "Авто-датчик D3" else "Watch D3 Auto"),
                    color = PulseColors.TextMuted,
                    fontSize = 11.sp,
                )
            }
        }
        Spacer(Modifier.height(8.dp))
        // Extended Watch D3 DictSync Vitals: Daytime HRV (500044), Emotion (500031), Sleep Apnea (500002)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val emoTxt = latestEmo?.let {
                when (it.status) {
                    1 -> if (s.ru) "Приятное" else "Pleasant"
                    2 -> if (s.ru) "Спокойное" else "Neutral"
                    3 -> if (s.ru) "Напряжён." else "Unpleasant"
                    else -> "#${it.status}"
                }
            } ?: "--"
            val apneaTxt = latestApnea?.let {
                when (it.level) {
                    0 -> if (s.ru) "Норма" else "Low Risk"
                    1 -> if (s.ru) "Умерен." else "Moderate"
                    else -> if (s.ru) "Высокий" else "High Risk"
                }
            } ?: "--"
            StageChip(
                modifier = Modifier.weight(1f),
                label = s.hrvDayLabel,
                dur = latestHrv?.let { "${it.rmssdMs.toInt()} ms" } ?: "--",
                pct = if (state.hrvRecords.isNotEmpty()) "${state.hrvRecords.size} pts" else "500044",
                color = PulseColors.Violet,
            )
            StageChip(
                modifier = Modifier.weight(1f),
                label = s.emotionLabel,
                dur = emoTxt,
                pct = latestEmo?.let { formatTimeShort(it.tsMs) } ?: "500031",
                color = PulseColors.Emerald,
            )
            StageChip(
                modifier = Modifier.weight(1f),
                label = s.apneaLabel,
                dur = apneaTxt,
                pct = latestApnea?.let { formatDateShort(it.tsMs) } ?: "500002",
                color = PulseColors.Cyan,
            )
        }
    }
}

@Composable
private fun EcgWaveformCard(
    state: PulseUiState,
    s: Strings,
    onShareIntent: (Intent, String) -> Unit,
) {
    val ecgs = state.ecgRecords
    var idx by rememberSaveable { mutableIntStateOf(0) }
    val safeIdx = idx.coerceIn(0, (ecgs.size - 1).coerceAtLeast(0))
    val rec = ecgs.getOrNull(safeIdx)

    GlassCard(accentBorder = rec != null) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    modifier = Modifier
                        .size(34.dp)
                        .clip(CircleShape)
                        .background(PulseColors.RoseSoft),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Rounded.MonitorHeart, null, tint = PulseColors.Rose, modifier = Modifier.size(19.dp))
                }
                Spacer(Modifier.width(8.dp))
                Column {
                    Text(s.ecgTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
                    if (rec != null) {
                        Text(
                            "${formatDateTimeShort(rec.startMs)} · ${rec.durationSecs}s",
                            color = PulseColors.TextMuted,
                            fontSize = 11.sp,
                        )
                    }
                }
            }
            if (ecgs.size > 1) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { if (safeIdx + 1 < ecgs.size) idx = safeIdx + 1 }, enabled = safeIdx + 1 < ecgs.size, modifier = Modifier.size(30.dp)) {
                        Icon(Icons.Rounded.ChevronLeft, null, tint = if (safeIdx + 1 < ecgs.size) PulseColors.Cyan else PulseColors.TextMuted)
                    }
                    Text("${safeIdx + 1}/${ecgs.size}", color = PulseColors.TextSecondary, fontSize = 11.sp)
                    IconButton(onClick = { if (safeIdx > 0) idx = safeIdx - 1 }, enabled = safeIdx > 0, modifier = Modifier.size(30.dp)) {
                        Icon(Icons.Rounded.ChevronRight, null, tint = if (safeIdx > 0) PulseColors.Cyan else PulseColors.TextMuted)
                    }
                }
            }
        }
        Spacer(Modifier.height(10.dp))
        if (rec == null) {
            Text(s.ecgEmpty, color = PulseColors.TextMuted, fontSize = 12.sp, lineHeight = 17.sp)
        } else {
            val rhythmColor = when (rec.arrhythmiaType) {
                0 -> PulseColors.Emerald
                3, 4 -> PulseColors.Rose
                else -> PulseColors.Amber
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                StatusPill(rec.arrhythmiaLabel, rhythmColor)
                Text("♥ ${rec.avgHr} BPM · ${rec.sampleRateHz} Hz", color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 13.sp)
            }
            Spacer(Modifier.height(8.dp))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(124.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(Color(0xFF0A0F1A))
                    .border(1.dp, PulseColors.Rose.copy(alpha = 0.25f), RoundedCornerShape(14.dp))
                    .padding(6.dp),
            ) {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    // 25mm/s subtle medical ECG grid
                    val step = 18f
                    var gx = 0f
                    var cIdx = 0
                    while (gx <= size.width) {
                        drawLine(
                            color = PulseColors.Rose.copy(alpha = if (cIdx % 5 == 0) 0.22f else 0.08f),
                            start = Offset(gx, 0f),
                            end = Offset(gx, size.height),
                            strokeWidth = if (cIdx % 5 == 0) 1.2f else 0.7f,
                        )
                        gx += step; cIdx++
                    }
                    var gy = 0f
                    var rIdx = 0
                    while (gy <= size.height) {
                        drawLine(
                            color = PulseColors.Rose.copy(alpha = if (rIdx % 5 == 0) 0.22f else 0.08f),
                            start = Offset(0f, gy),
                            end = Offset(size.width, gy),
                            strokeWidth = if (rIdx % 5 == 0) 1.2f else 0.7f,
                        )
                        gy += step; rIdx++
                    }
                    val pts = rec.samples.take(1200)
                    if (pts.size >= 2) {
                        val minV = pts.minOrNull() ?: -1f
                        val maxV = pts.maxOrNull() ?: 1f
                        val span = (maxV - minV).coerceAtLeast(0.2f)
                        val sx = size.width / (pts.size - 1).coerceAtLeast(1)
                        val path = Path()
                        pts.forEachIndexed { k, v ->
                            val px = k * sx
                            val py = size.height - 8f - ((v - minV) / span) * (size.height - 16f)
                            if (k == 0) path.moveTo(px, py) else path.lineTo(px, py)
                        }
                        drawPath(path, PulseColors.Emerald, style = Stroke(2.2f, cap = StrokeCap.Round))
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            OutlinedButton(
                onClick = {
                    PulseController.exportEcgPngShareIntent(rec)?.let { intent ->
                        onShareIntent(intent, "Share Watch D3 ECG Report")
                    }
                },
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(12.dp),
            ) {
                Icon(Icons.Rounded.Share, null, Modifier.size(16.dp), tint = PulseColors.Cyan)
                Spacer(Modifier.width(6.dp))
                Text(s.ecgSharePng, color = PulseColors.TextPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

@Composable
private fun AbpmSummaryStrip(rows: List<BloodPressureRow>, s: Strings) {
    val dayRows = remember(rows) {
        rows.filter { r ->
            val cal = Calendar.getInstance().apply { timeInMillis = r.tsMs }
            cal.get(Calendar.HOUR_OF_DAY) in 7..21
        }
    }
    val nightRows = remember(rows) {
        rows.filter { r ->
            val cal = Calendar.getInstance().apply { timeInMillis = r.tsMs }
            val h = cal.get(Calendar.HOUR_OF_DAY)
            h >= 22 || h < 7
        }
    }
    val daySys = dayRows.takeIf { it.isNotEmpty() }?.map { it.systolic }?.average()?.toInt()
    val dayDia = dayRows.takeIf { it.isNotEmpty() }?.map { it.diastolic }?.average()?.toInt()
    val nightSys = nightRows.takeIf { it.isNotEmpty() }?.map { it.systolic }?.average()?.toInt()
    val nightDia = nightRows.takeIf { it.isNotEmpty() }?.map { it.diastolic }?.average()?.toInt()
    val dippingPct = if (daySys != null && nightSys != null && daySys > 0) {
        (((daySys - nightSys).toFloat() / daySys) * 100f).toInt()
    } else null

    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        StageChip(
            modifier = Modifier.weight(1f),
            label = s.abpmDay,
            dur = if (daySys != null && dayDia != null) "$daySys/$dayDia" else "--",
            pct = "${dayRows.size}×",
            color = PulseColors.Cyan,
        )
        StageChip(
            modifier = Modifier.weight(1f),
            label = s.abpmNight,
            dur = if (nightSys != null && nightDia != null) "$nightSys/$nightDia" else "--",
            pct = "${nightRows.size}×",
            color = PulseColors.Violet,
        )
        StageChip(
            modifier = Modifier.weight(1f),
            label = s.abpmDipping,
            dur = dippingPct?.let { "${it}%" } ?: "--",
            pct = when {
                dippingPct == null -> "ABPM"
                dippingPct in 10..20 -> if (s.ru) "Норма" else "Dipper"
                else -> if (s.ru) "Вним." else "Flat"
            },
            color = if (dippingPct in 10..20) PulseColors.Emerald else PulseColors.Amber,
        )
    }
}

@Composable
private fun ActivityAndWorkoutsCard(
    state: PulseUiState,
    s: Strings,
    onSelectWorkout: (WorkoutRow) -> Unit,
) {
    val steps = state.steps ?: 0
    val goal = state.config.watchStepGoal.coerceAtLeast(1000)
    val pct = (steps.toFloat() / goal).coerceIn(0f, 1f)
    val distKm = (state.distanceM ?: 0) / 1000f

    GlassCard {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.AutoMirrored.Rounded.DirectionsRun, null, tint = PulseColors.Emerald, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.activityTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
            }
            StatusPill("${(pct * 100).toInt()}%", PulseColors.Emerald)
        }
        Spacer(Modifier.height(10.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text("$steps / $goal", color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 18.sp)
            Text(
                "${state.calories ?: 0} kcal · %.2f km".format(Locale.US, distKm),
                color = PulseColors.TextSecondary,
                fontSize = 12.sp,
            )
        }
        Spacer(Modifier.height(6.dp))
        LinearProgressIndicator(
            progress = { pct },
            modifier = Modifier
                .fillMaxWidth()
                .height(8.dp)
                .clip(RoundedCornerShape(4.dp)),
            color = PulseColors.Emerald,
            trackColor = Color(0x33FFFFFF),
        )

        if (state.workouts.isNotEmpty()) {
            Spacer(Modifier.height(12.dp))
            state.workouts.take(6).forEach { w ->
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 3.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(Color(0x550A101E))
                        .clickable { onSelectWorkout(w) }
                        .padding(10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text(HealthConnectManager.huaweiSportName(w.sportType), color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                            if (w.gpsPoints.isNotEmpty()) {
                                StatusPill("GPS · ${w.gpsPoints.size}", PulseColors.Cyan)
                            }
                        }
                        Text(
                            "${formatDateTimeShort(w.startSecs * 1000L)} · ${formatMinutes(w.durationSecs / 60)}",
                            color = PulseColors.TextMuted,
                            fontSize = 11.sp,
                        )
                    }
                    Column(horizontalAlignment = Alignment.End) {
                        Text("${w.calories} kcal", color = PulseColors.Amber, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                        val km = w.distanceM / 1000f
                        Text(
                            buildString {
                                if (km > 0.05f) append("%.2f km".format(Locale.US, km))
                                w.avgHr?.let {
                                    if (isNotEmpty()) append(" · ")
                                    append("♥ $it")
                                }
                            },
                            color = PulseColors.TextSecondary,
                            fontSize = 11.sp,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun WorkoutDetailDialog(
    workout: WorkoutRow,
    s: Strings,
    onDismiss: () -> Unit,
    onShareGpx: () -> Unit,
) {
    val km = workout.distanceM / 1000f
    val paceMinPerKm = if (km > 0.05f) (workout.durationSecs / 60f) / km else null
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = PulseColors.GlassElevated,
        title = {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Rounded.Route, null, tint = PulseColors.Cyan)
                Text(HealthConnectManager.huaweiSportName(workout.sportType), color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold)
            }
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(formatDateTimeShort(workout.startSecs * 1000L), color = PulseColors.TextMuted, fontSize = 12.sp)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    CompactStat(if (s.ru) "Время" else "Time", formatMinutes(workout.durationSecs / 60))
                    CompactStat(if (s.ru) "Дист." else "Dist", "%.2f km".format(Locale.US, km))
                    CompactStat("kcal", "${workout.calories}")
                    CompactStat("HR", workout.avgHr?.let { "$it/${workout.maxHr ?: it}" } ?: "--")
                }
                if (paceMinPerKm != null) {
                    val pm = paceMinPerKm.toInt()
                    val ps = ((paceMinPerKm - pm) * 60).toInt()
                    Text(
                        "${if (s.ru) "Средний темп" else "Avg Pace"}: %d:%02d /km · ${workout.steps} steps".format(pm, ps),
                        color = PulseColors.TextSecondary,
                        fontSize = 12.sp,
                    )
                }
                if (workout.gpsPoints.size >= 2) {
                    GpsRouteCanvas(workout.gpsPoints)
                } else {
                    Text(
                        if (s.ru) "Для этой тренировки нет GPS-трека." else "No GPS trajectory recorded for this workout.",
                        color = PulseColors.TextMuted,
                        fontSize = 12.sp,
                    )
                }
            }
        },
        confirmButton = {
            if (workout.gpsPoints.isNotEmpty()) {
                Button(
                    onClick = onShareGpx,
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                ) {
                    Icon(Icons.Rounded.Share, null, Modifier.size(16.dp))
                    Spacer(Modifier.width(5.dp))
                    Text(s.gpxExport, fontWeight = FontWeight.Bold)
                }
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(if (s.ru) "Закрыть" else "Close", color = PulseColors.TextSecondary) }
        },
    )
}

@Composable
private fun GpsRouteCanvas(points: List<GpsPointRow>) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(150.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(Color(0xFF080E1A))
            .border(1.dp, PulseColors.Cyan.copy(alpha = 0.3f), RoundedCornerShape(14.dp))
            .padding(12.dp),
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            val minLat = points.minOf { it.lat }
            val maxLat = points.maxOf { it.lat }
            val minLon = points.minOf { it.lon }
            val maxLon = points.maxOf { it.lon }
            val latSpan = (maxLat - minLat).coerceAtLeast(1e-5)
            val lonSpan = (maxLon - minLon).coerceAtLeast(1e-5)
            val path = Path()
            points.forEachIndexed { idx, p ->
                val x = (((p.lon - minLon) / lonSpan) * size.width).toFloat()
                val y = (size.height - ((p.lat - minLat) / latSpan) * size.height).toFloat()
                if (idx == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
            drawPath(path, PulseColors.Cyan, style = Stroke(3.2f, cap = StrokeCap.Round))
            val s0 = points.first()
            val s1 = points.last()
            drawCircle(
                PulseColors.Emerald,
                5f,
                Offset((((s0.lon - minLon) / lonSpan) * size.width).toFloat(), (size.height - ((s0.lat - minLat) / latSpan) * size.height).toFloat()),
            )
            drawCircle(
                PulseColors.Rose,
                5f,
                Offset((((s1.lon - minLon) / lonSpan) * size.width).toFloat(), (size.height - ((s1.lat - minLat) / latSpan) * size.height).toFloat()),
            )
        }
    }
}

// ============================================================================
// 7. Google Fit / Android Health Connect Dedicated Card
// ============================================================================

@Composable
private fun GoogleFitDetailCard(
    state: PulseUiState,
    s: Strings,
    onRequestHealthPermissions: () -> Unit,
    onExportCsv: () -> Unit,
) {
    val hc = state.healthConnect
    val allGranted = hc.available && hc.grantedCount >= hc.totalCount && hc.totalCount > 0

    GlassCard(accentBorder = hc.grantedCount > 0) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.MonitorHeart, null, tint = PulseColors.Emerald, modifier = Modifier.size(21.dp))
                Spacer(Modifier.width(8.dp))
                Text(s.fitTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
            }
            StatusPill(
                text = if (hc.grantedCount > 0) "${hc.grantedCount}/${hc.totalCount}" else "Off",
                color = if (allGranted) PulseColors.Emerald else if (hc.grantedCount > 0) PulseColors.Amber else PulseColors.TextMuted,
            )
        }
        Spacer(Modifier.height(6.dp))
        Text(
            if (s.ru) {
                "Прямая запись в Android Health Connect — Google Fit автоматически получает сон (фазы TruSleep), пульс 24ч, пульс покоя, HRV, давление, SpO2, дыхание, шаги, калории и тренировки без дубликатов.\n\nОдин раз включите в Google Fit → Профиль → Настройки → «Синхронизация Google Fit с сервисом Здоровье и спорт»."
            } else {
                "Writes straight into Android Health Connect so Google Fit automatically displays TruSleep stages, 24h Heart Rate, Resting HR, HRV, Blood Pressure, SpO2, Breathing Rate, Steps, Calories, Distance, and Workouts with zero duplicates.\n\nOne-time setup: open Google Fit → Profile → Settings → turn on 'Sync Fit with Health Connect'."
            },
            color = PulseColors.TextSecondary,
            fontSize = 12.sp,
            lineHeight = 17.sp,
        )

        if (state.config.lastHcSyncSummary.isNotBlank()) {
            Spacer(Modifier.height(8.dp))
            Text(
                state.config.lastHcSyncSummary,
                color = PulseColors.Emerald,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
            )
        }

        Spacer(Modifier.height(8.dp))
        ToggleRow(s.fitAutoSync, state.config.healthConnectAutoSync) { en ->
            PulseController.updateConfig { it.copy(healthConnectAutoSync = en) }
        }
        Spacer(Modifier.height(8.dp))

        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (!allGranted) {
                Button(
                    onClick = onRequestHealthPermissions,
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                    shape = RoundedCornerShape(14.dp),
                ) { Text(s.fitConnect, fontWeight = FontWeight.Bold, fontSize = 12.sp) }
            }
            if (hc.grantedCount > 0) {
                Button(
                    onClick = { PulseController.syncToHealthConnect() },
                    enabled = !state.healthSyncing,
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Emerald, contentColor = Color(0xFF04131E)),
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Text(if (state.healthSyncing) s.syncing else s.fitSyncNow, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(
                onClick = { PulseController.openGoogleFit() },
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(12.dp),
            ) {
                Icon(Icons.AutoMirrored.Rounded.OpenInNew, null, Modifier.size(15.dp), tint = PulseColors.Cyan)
                Spacer(Modifier.width(5.dp))
                Text(s.fitOpen, color = PulseColors.TextPrimary, fontSize = 12.sp)
            }
            OutlinedButton(
                onClick = { PulseController.openHealthConnectSettings() },
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(12.dp),
            ) { Text(s.fitSettings, color = PulseColors.TextSecondary, fontSize = 11.sp, maxLines = 1) }
        }
        Spacer(Modifier.height(6.dp))
        OutlinedButton(
            onClick = onExportCsv,
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(12.dp),
        ) {
            Icon(Icons.Rounded.Download, null, Modifier.size(16.dp), tint = PulseColors.Cyan)
            Spacer(Modifier.width(6.dp))
            Text("${s.exportCsv} (${state.totalSavedSamples} rows)", color = PulseColors.TextPrimary, fontSize = 12.sp)
        }
    }
}

// ============================================================================
// Reusable Charts, Rings & Formatting Helpers
// ============================================================================

@Composable
private fun ScoreRing(score: Int, color: Color, label: String, sizeDp: Int) {
    Box(modifier = Modifier.size(sizeDp.dp), contentAlignment = Alignment.Center) {
        Canvas(modifier = Modifier.fillMaxSize().padding(4.dp)) {
            val stroke = Stroke(width = 8.dp.toPx(), cap = StrokeCap.Round)
            drawArc(
                color = Color(0x28FFFFFF),
                startAngle = 0f,
                sweepAngle = 360f,
                useCenter = false,
                style = stroke,
            )
            drawArc(
                color = color,
                startAngle = -90f,
                sweepAngle = (score.coerceIn(0, 100) / 100f) * 360f,
                useCenter = false,
                style = stroke,
            )
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text("$score", color = PulseColors.TextPrimary, fontSize = 22.sp, fontWeight = FontWeight.Bold)
            Text(label, color = PulseColors.TextMuted, fontSize = 9.sp, maxLines = 1)
        }
    }
}

@Composable
private fun SmoothLineChart(
    values: List<Float>,
    color: Color,
    emptyText: String,
    heightDp: Int,
) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(heightDp.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(Color(0x55060A12))
            .border(1.dp, Color(0x18FFFFFF), RoundedCornerShape(14.dp))
            .padding(8.dp),
    ) {
        if (values.size < 2) {
            Text(
                emptyText,
                color = PulseColors.TextMuted,
                fontSize = 12.sp,
                modifier = Modifier.align(Alignment.Center),
            )
        } else {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val minV = (values.minOrNull() ?: 50f) - 5f
                val maxV = (values.maxOrNull() ?: 120f) + 5f
                val span = (maxV - minV).coerceAtLeast(10f)
                val stepX = size.width / (values.size - 1).coerceAtLeast(1)
                val path = Path()
                val fillPath = Path()
                values.forEachIndexed { idx, v ->
                    val x = idx * stepX
                    val y = size.height - ((v - minV) / span) * size.height
                    if (idx == 0) {
                        path.moveTo(x, y)
                        fillPath.moveTo(x, size.height)
                        fillPath.lineTo(x, y)
                    } else {
                        path.lineTo(x, y)
                        fillPath.lineTo(x, y)
                    }
                }
                fillPath.lineTo(size.width, size.height)
                fillPath.close()
                drawPath(
                    fillPath,
                    brush = Brush.verticalGradient(listOf(color.copy(alpha = 0.28f), Color.Transparent)),
                )
                drawPath(path, color = color, style = Stroke(width = 3f, cap = StrokeCap.Round))
                val lastY = size.height - ((values.last() - minV) / span) * size.height
                drawCircle(color = color, radius = 5f, center = Offset(size.width, lastY))
            }
        }
    }
}

@Composable
private fun CompactStat(label: String, value: String) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(value, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 14.sp)
        Text(label, color = PulseColors.TextMuted, fontSize = 10.sp)
    }
}

private fun formatMinutes(totalMin: Int): String {
    val h = totalMin / 60
    val m = totalMin % 60
    return if (h > 0) "${h}h ${m}m" else "${m}m"
}

private fun formatDateShort(ms: Long): String =
    SimpleDateFormat("MMM d", Locale.getDefault()).format(Date(ms))

private fun formatTimeShort(ms: Long): String =
    SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(ms))

private fun formatDateTimeShort(ms: Long): String =
    SimpleDateFormat("MMM d · HH:mm", Locale.getDefault()).format(Date(ms))
