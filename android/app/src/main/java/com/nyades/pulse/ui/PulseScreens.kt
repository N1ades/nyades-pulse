package com.nyades.pulse.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bluetooth
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Router
import androidx.compose.material.icons.rounded.Vibration
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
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
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.nyades.pulse.service.PulseController
import com.nyades.pulse.service.PulseUiState

private fun copyText(context: Context, label: String, text: String) {
    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
    cm.setPrimaryClip(ClipData.newPlainText(label, text))
    PulseController.postNotice("Copied $label")
}

@Composable
fun StatusPill(text: String, color: Color) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(50))
            .background(color.copy(alpha = 0.16f))
            .border(1.dp, color.copy(alpha = 0.45f), RoundedCornerShape(50))
            .padding(horizontal = 10.dp, vertical = 4.dp),
    ) {
        Text(text, color = color, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
fun PulseTabScreen(state: PulseUiState, s: Strings, onExportCsv: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Hero Heart Rate Card
        GlassCard(accentBorder = state.hrLive || state.heartSpikeActive) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(
                        modifier = Modifier
                            .size(40.dp)
                            .clip(CircleShape)
                            .background(PulseColors.RoseSoft),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            Icons.Rounded.Favorite,
                            contentDescription = null,
                            tint = if (state.hrLive) PulseColors.Rose else PulseColors.TextMuted,
                            modifier = Modifier.size(22.dp),
                        )
                    }
                    Spacer(Modifier.width(12.dp))
                    Column {
                        Text(
                            text = if (state.bpm > 0) "${state.bpm}" else "--",
                            color = PulseColors.TextPrimary,
                            fontSize = 46.sp,
                            fontWeight = FontWeight.Bold,
                            letterSpacing = (-1.5).sp,
                        )
                        Text("BPM · ${state.hrZone}", color = PulseColors.TextSecondary, fontSize = 13.sp)
                    }
                }
                Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    StatusPill(
                        text = when {
                            state.bridgeClientIp != null -> "PC Bridge Active"
                            state.watchConnected -> "Watch Live"
                            state.bleConnected -> "BLE Live"
                            else -> "Standby"
                        },
                        color = when {
                            state.bridgeClientIp != null -> PulseColors.Emerald
                            state.watchConnected || state.bleConnected -> PulseColors.Cyan
                            else -> PulseColors.TextMuted
                        },
                    )
                    if (state.heartSpikeActive) {
                        StatusPill("HeartSpike ${(state.heartSpike * 100).toInt()}%", PulseColors.Rose)
                    }
                }
            }

            Spacer(Modifier.height(14.dp))
            HrSparkline(history = state.hrHistory, spike = state.heartSpikeActive)
            Spacer(Modifier.height(12.dp))

            // Min / Avg / Max / Baseline bar
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                MiniStat("Min", if (state.minBpm > 0) "${state.minBpm}" else "--")
                MiniStat("Avg", if (state.avgBpm > 0) "${state.avgBpm}" else "--")
                MiniStat("Max", if (state.maxBpm > 0) "${state.maxBpm}" else "--")
                MiniStat("Base", if (state.baselineBpm > 0) "${state.baselineBpm}" else "--")
            }
        }

        // 5-Tile Health Grid
        GlassCard {
            Text("Health Telemetry", color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            Spacer(Modifier.height(10.dp))
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                MetricTile(
                    Modifier.weight(1f),
                    "HRV",
                    state.hrvMs?.let { "${it.toInt()} ms" } ?: "--",
                    PulseColors.Violet,
                )
                MetricTile(
                    Modifier.weight(1f),
                    "SpO2",
                    state.spo2?.let { "$it%" } ?: "--",
                    PulseColors.Cyan,
                )
                MetricTile(
                    Modifier.weight(1f),
                    "Battery",
                    state.battery?.let { "$it%" } ?: "--",
                    PulseColors.Emerald,
                )
            }
            Spacer(Modifier.height(10.dp))
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                MetricTile(
                    Modifier.weight(1f),
                    "Steps",
                    state.steps?.toString() ?: "--",
                    PulseColors.Amber,
                )
                MetricTile(
                    Modifier.weight(1f),
                    "Calories",
                    state.calories?.let { "$it kcal" } ?: "--",
                    PulseColors.Rose,
                )
                MetricTile(
                    Modifier.weight(1f),
                    "Saved",
                    "${state.totalSavedSamples}",
                    PulseColors.TextSecondary,
                )
            }
        }

        // Live HR controls & CSV export
        GlassCard {
            ToggleRow(
                label = s.liveHr,
                checked = state.config.liveHrEnabled,
                onCheckedChange = { PulseController.setLiveHr(it) },
            )
            ToggleRow(
                label = s.activeRri,
                checked = state.config.liveHrActiveRri,
                onCheckedChange = { PulseController.setLiveHr(state.config.liveHrEnabled, it) },
            )
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = onExportCsv,
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Icon(Icons.Rounded.Download, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(s.exportCsv, fontWeight = FontWeight.SemiBold)
                }
                OutlinedButton(
                    onClick = { PulseController.resetHrSession() },
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Text(s.resetSession, color = PulseColors.TextPrimary)
                }
            }
        }
        Spacer(Modifier.height(20.dp))
    }
}

@Composable
private fun HrSparkline(history: List<Int>, spike: Boolean) {
    val lineColor = if (spike) PulseColors.Rose else PulseColors.Cyan
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(92.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(Color(0x55060A12))
            .border(1.dp, Color(0x18FFFFFF), RoundedCornerShape(14.dp))
            .padding(8.dp),
    ) {
        if (history.size < 2) {
            Text(
                "Waiting for heart-rate stream…",
                color = PulseColors.TextMuted,
                fontSize = 12.sp,
                modifier = Modifier.align(Alignment.Center),
            )
        } else {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val minV = (history.minOrNull() ?: 50) - 6
                val maxV = (history.maxOrNull() ?: 120) + 6
                val span = (maxV - minV).coerceAtLeast(12).toFloat()
                val stepX = size.width / (history.size - 1).coerceAtLeast(1)
                val path = Path()
                val fillPath = Path()
                history.forEachIndexed { idx, bpm ->
                    val x = idx * stepX
                    val y = size.height - ((bpm - minV) / span) * size.height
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
                    brush = Brush.verticalGradient(listOf(lineColor.copy(alpha = 0.28f), Color.Transparent)),
                )
                drawPath(path, color = lineColor, style = Stroke(width = 3.2f, cap = StrokeCap.Round))
                val lastY = size.height - ((history.last() - minV) / span) * size.height
                drawCircle(color = lineColor, radius = 5.5f, center = Offset(size.width, lastY))
            }
        }
    }
}

@Composable
private fun MiniStat(label: String, value: String) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(value, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
        Text(label, color = PulseColors.TextMuted, fontSize = 11.sp)
    }
}

@Composable
private fun MetricTile(modifier: Modifier, label: String, value: String, accent: Color) {
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(14.dp))
            .background(Color(0x660B1120))
            .border(1.dp, accent.copy(alpha = 0.25f), RoundedCornerShape(14.dp))
            .padding(10.dp),
    ) {
        Text(label, color = PulseColors.TextMuted, fontSize = 11.sp)
        Spacer(Modifier.height(2.dp))
        Text(value, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
    }
}

@Composable
fun ToggleRow(
    label: String,
    checked: Boolean,
    subtitle: String? = null,
    enabled: Boolean = true,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 5.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
            Text(
                label,
                color = if (enabled) PulseColors.TextPrimary else PulseColors.TextMuted,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
            )
            if (!subtitle.isNullOrBlank()) {
                Text(
                    subtitle,
                    color = PulseColors.TextMuted,
                    fontSize = 11.sp,
                    lineHeight = 14.sp,
                )
            }
        }
        Switch(
            checked = checked,
            enabled = enabled,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Color(0xFF04131E),
                checkedTrackColor = PulseColors.Cyan,
            ),
        )
    }
}

// ============================================================================
// Tab 2: PC Bridge (Flagship) + Watch / BLE Source
// ============================================================================

@Composable
fun BridgeTabScreen(state: PulseUiState, s: Strings, onRequestBtPermissions: () -> Unit) {
    val ctx = LocalContext.current
    val focusManager = LocalFocusManager.current
    val cfg = state.config
    var showAllBt by remember { mutableStateOf(false) }
    var showHuaweiId by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // ── 1. Watch Connection Card (Primary, 5-Stage Visual Stepper) ──
        GlassCard(accentBorder = state.watchConnected || state.watchWaitingConfirm) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier.weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.Bluetooth, null, tint = PulseColors.Cyan, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(s.watchSource, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
                }
                IconButton(onClick = {
                    onRequestBtPermissions()
                    PulseController.refreshBondedWatches()
                }) {
                    Icon(Icons.Rounded.Refresh, s.refresh, tint = PulseColors.Cyan)
                }
            }

            // Full-width mode selector (never wraps onto multiple lines)
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = cfg.deviceMode == "huawei",
                    onClick = { PulseController.updateConfig { it.copy(deviceMode = "huawei") } },
                    label = { Text("Huawei Watch", maxLines = 1) },
                    modifier = Modifier.weight(1f),
                )
                FilterChip(
                    selected = cfg.deviceMode == "ble",
                    onClick = { PulseController.updateConfig { it.copy(deviceMode = "ble") } },
                    label = { Text("BLE 0x180D", maxLines = 1) },
                    modifier = Modifier.weight(1f),
                )
            }
            Spacer(Modifier.height(10.dp))

            if (cfg.deviceMode == "huawei") {
                val watchList = if (showAllBt) {
                    state.bondedWatches
                } else {
                    state.bondedWatches.filter { it.likelyHuawei }.ifEmpty { state.bondedWatches }
                }
                if (watchList.isEmpty()) {
                    Text(
                        "Pair your Huawei Watch in Android Bluetooth Settings first, then tap Refresh.",
                        color = PulseColors.TextMuted,
                        fontSize = 12.sp,
                    )
                    Spacer(Modifier.height(6.dp))
                    OutlinedButton(
                        onClick = { runCatching { ctx.startActivity(Intent(Settings.ACTION_BLUETOOTH_SETTINGS)) } },
                        shape = RoundedCornerShape(12.dp),
                    ) { Text(s.openBtSettings, color = PulseColors.Cyan, fontSize = 12.sp) }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        watchList.take(5).forEach { w ->
                            val selected = w.address.equals(cfg.watchMac, ignoreCase = true)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(if (selected) PulseColors.CyanSoft else Color(0x550A101E))
                                    .border(
                                        1.dp,
                                        if (selected) PulseColors.Cyan else Color(0x1FFFFFFF),
                                        RoundedCornerShape(12.dp),
                                    )
                                    .clickable { PulseController.selectWatch(w) }
                                    .padding(10.dp),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(Modifier.weight(1f)) {
                                    Text(w.name, color = PulseColors.TextPrimary, fontWeight = FontWeight.Medium, fontSize = 14.sp)
                                    Text(w.address, color = PulseColors.TextMuted, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
                                }
                                if (selected) {
                                    StatusPill(
                                        text = if (state.watchConnected) "Connected" else "Selected",
                                        color = if (state.watchConnected) PulseColors.Emerald else PulseColors.Cyan,
                                    )
                                }
                            }
                        }
                        if (state.bondedWatches.size > watchList.size || showAllBt) {
                            Text(
                                text = if (showAllBt) "Hide non-watch Bluetooth devices" else "Show all ${state.bondedWatches.size} paired Bluetooth devices",
                                color = PulseColors.TextMuted,
                                fontSize = 11.sp,
                                modifier = Modifier
                                    .padding(top = 2.dp)
                                    .clickable { showAllBt = !showAllBt },
                            )
                        }
                    }
                }

                Spacer(Modifier.height(10.dp))
                val idValid = cfg.huaweiId.trim().length in 6..32
                OutlinedTextField(
                    value = cfg.huaweiId,
                    onValueChange = { v -> PulseController.updateConfig { it.copy(huaweiId = v.filter { ch -> ch.isDigit() }) } },
                    label = { Text(s.huaweiIdLabel) },
                    visualTransformation = if (showHuaweiId) VisualTransformation.None else PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    trailingIcon = {
                        IconButton(onClick = { showHuaweiId = !showHuaweiId }) {
                            Icon(
                                if (showHuaweiId) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                                contentDescription = "Toggle visibility",
                                tint = PulseColors.TextSecondary,
                            )
                        }
                    },
                    supportingText = {
                        Text(
                            s.huaweiIdHint,
                            color = if (!idValid) PulseColors.Amber else PulseColors.TextMuted,
                            fontSize = 11.sp,
                        )
                    },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )

                // Live 5-Stage Visual Connection Stepper (hidden while PC Bridge actively owns Watch RFCOMM)
                if ((state.watchStage > 0 || state.watchConnected || state.watchStageFailed) && state.bridgeClientIp == null) {
                    Spacer(Modifier.height(8.dp))
                    WatchConnectionStepper(state)
                }

                // Huge impossible-to-miss watch confirmation banner during 01/2C prompt
                if (state.watchWaitingConfirm) {
                    Spacer(Modifier.height(10.dp))
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(14.dp))
                            .background(PulseColors.EmeraldSoft)
                            .border(1.5.dp, PulseColors.Emerald, RoundedCornerShape(14.dp))
                            .padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(22.dp),
                            color = PulseColors.Emerald,
                            strokeWidth = 2.5.dp,
                        )
                        Spacer(Modifier.width(10.dp))
                        Column(Modifier.weight(1f)) {
                            Text(
                                "Tap ✓ on your Watch screen now!",
                                color = PulseColors.Emerald,
                                fontWeight = FontWeight.Bold,
                                fontSize = 14.sp,
                            )
                            Text(
                                "Waiting for wrist confirmation (${state.watchConfirmSeconds}s left)…",
                                color = PulseColors.TextPrimary,
                                fontSize = 12.sp,
                            )
                        }
                    }
                }

                // Clear PC Bridge active notice so user never wonders why Watch RFCOMM is busy
                if (state.bridgeClientIp != null && !state.watchConnected) {
                    Spacer(Modifier.height(10.dp))
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(14.dp))
                            .background(PulseColors.EmeraldSoft)
                            .border(1.dp, PulseColors.Emerald.copy(alpha = 0.55f), RoundedCornerShape(14.dp))
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            "PC Bridge Active (${state.bridgeClientIp})",
                            color = PulseColors.Emerald,
                            fontWeight = FontWeight.Bold,
                            fontSize = 13.sp,
                        )
                        Text(
                            s.pcOwnsWatchBanner,
                            color = PulseColors.TextPrimary,
                            fontSize = 11.sp,
                            lineHeight = 16.sp,
                        )
                    }
                }

                Spacer(Modifier.height(10.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    when {
                        state.watchConnecting -> {
                            OutlinedButton(
                                onClick = { PulseController.cancelWatchConnect() },
                                modifier = Modifier.weight(1f),
                                shape = RoundedCornerShape(14.dp),
                            ) { Text(s.cancel, color = PulseColors.Rose, fontWeight = FontWeight.SemiBold) }
                        }
                        state.watchConnected -> {
                            OutlinedButton(
                                onClick = { PulseController.disconnectWatch() },
                                modifier = Modifier.weight(1f),
                                shape = RoundedCornerShape(14.dp),
                            ) { Text(s.disconnect, color = PulseColors.Rose, fontWeight = FontWeight.SemiBold) }
                            OutlinedButton(
                                onClick = {
                                    onRequestBtPermissions()
                                    PulseController.connectWatch(forceRepair = true)
                                },
                                shape = RoundedCornerShape(14.dp),
                            ) { Text(s.repairWatch, color = PulseColors.TextPrimary) }
                        }
                        else -> {
                            Button(
                                onClick = {
                                    focusManager.clearFocus()
                                    onRequestBtPermissions()
                                    PulseController.connectWatch(forceRepair = false)
                                },
                                modifier = Modifier.weight(1f),
                                colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                                shape = RoundedCornerShape(14.dp),
                            ) {
                                Text(
                                    when {
                                        state.bridgeClientIp != null -> s.useOnPhone
                                        state.watchHasSavedToken -> s.connect
                                        else -> s.pairAndConnect
                                    },
                                    fontWeight = FontWeight.Bold,
                                )
                            }
                            if (state.watchHasSavedToken && state.bridgeClientIp == null) {
                                OutlinedButton(
                                    onClick = {
                                        onRequestBtPermissions()
                                        PulseController.connectWatch(forceRepair = true)
                                    },
                                    shape = RoundedCornerShape(14.dp),
                                ) { Text(s.repairWatch, color = PulseColors.TextPrimary) }
                            }
                        }
                    }
                }
            } else {
                Text(state.bleStatus, color = if (state.bleConnected) PulseColors.Emerald else PulseColors.TextSecondary, fontSize = 13.sp)
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = {
                            onRequestBtPermissions()
                            PulseController.scanBle()
                        },
                        modifier = Modifier.weight(1f),
                        colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                        shape = RoundedCornerShape(14.dp),
                    ) { Text(s.scanBle, fontWeight = FontWeight.SemiBold) }
                    if (state.bleConnected) {
                        OutlinedButton(
                            onClick = { PulseController.disconnectBle() },
                            shape = RoundedCornerShape(14.dp),
                        ) { Text(s.disconnect, color = PulseColors.Rose) }
                    }
                }
                Spacer(Modifier.height(8.dp))
                state.bleDevices.forEach { d ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 3.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(Color(0x550A101E))
                            .border(1.dp, Color(0x22FFFFFF), RoundedCornerShape(12.dp))
                            .clickable { PulseController.connectBle(d) }
                            .padding(10.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column {
                            Text(d.name, color = PulseColors.TextPrimary, fontWeight = FontWeight.Medium)
                            Text("${d.address} · ${d.rssi} dBm", color = PulseColors.TextMuted, fontSize = 11.sp)
                        }
                        StatusPill("Connect", PulseColors.Cyan)
                    }
                }
            }
        }

        // ── 2. Flagship PC Bridge Card (Windows Nyades Pulse <-> Phone) ──
        GlassCard(accentBorder = state.bridgeRunning) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.Router, null, tint = PulseColors.Cyan, modifier = Modifier.size(22.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(s.pcBridgeTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp, maxLines = 1)
                }
                Switch(
                    checked = cfg.bridgeEnabled,
                    onCheckedChange = {
                        PulseController.ensureForegroundService()
                        PulseController.updateConfig { c -> c.copy(bridgeEnabled = it) }
                    },
                    colors = SwitchDefaults.colors(checkedThumbColor = Color(0xFF04131E), checkedTrackColor = PulseColors.Emerald),
                )
            }
            Text(s.pcBridgeDesc, color = PulseColors.TextSecondary, fontSize = 12.sp)
            Spacer(Modifier.height(10.dp))

            StatusPill(
                text = state.bridgeStatus,
                color = when {
                    state.bridgeClientIp != null -> PulseColors.Emerald
                    state.bridgePausedByPhone -> PulseColors.Amber
                    state.bridgeRunning -> PulseColors.Cyan
                    else -> PulseColors.TextMuted
                },
            )
            if (state.bridgePausedByPhone) {
                Spacer(Modifier.height(8.dp))
                OutlinedButton(
                    onClick = { PulseController.resumePcBridge() },
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(12.dp),
                ) { Text(s.resumePcBridge, color = PulseColors.Emerald, fontSize = 12.sp, fontWeight = FontWeight.Bold, maxLines = 1) }
            }
            if (state.batteryOptimized) {
                Spacer(Modifier.height(10.dp))
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .background(PulseColors.Amber.copy(alpha = 0.14f))
                        .border(1.dp, PulseColors.Amber.copy(alpha = 0.45f), RoundedCornerShape(12.dp))
                        .padding(horizontal = 10.dp, vertical = 7.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        s.batteryKeepAliveTitle,
                        color = PulseColors.Amber,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedButton(
                        onClick = { PulseController.requestIgnoreBatteryOptimizations() },
                        shape = RoundedCornerShape(10.dp),
                    ) { Text(s.batteryKeepAliveBtn, color = PulseColors.TextPrimary, fontSize = 11.sp) }
                }
            }
            Spacer(Modifier.height(12.dp))

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(14.dp))
                    .background(Color(0x88060B14))
                    .border(1.dp, PulseColors.GlassRimAccent, RoundedCornerShape(14.dp))
                    .padding(12.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Wi-Fi Bridge Address", color = PulseColors.TextMuted, fontSize = 11.sp)
                    Text(
                        "${state.localIp}:${cfg.bridgePort}",
                        color = PulseColors.Cyan,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.Bold,
                        fontSize = 16.sp,
                    )
                }
                IconButton(onClick = { copyText(ctx, "Bridge IP", state.localIp) }) {
                    Icon(Icons.Rounded.ContentCopy, "Copy IP", tint = PulseColors.TextPrimary)
                }
            }
            Spacer(Modifier.height(8.dp))

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(14.dp))
                    .background(Color(0x88060B14))
                    .border(1.dp, PulseColors.Emerald.copy(alpha = 0.45f), RoundedCornerShape(14.dp))
                    .padding(12.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column {
                    Text(s.pinLabel, color = PulseColors.TextMuted, fontSize = 11.sp)
                    Text(
                        cfg.bridgePin.chunked(3).joinToString(" "),
                        color = PulseColors.Emerald,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.Bold,
                        fontSize = 26.sp,
                        letterSpacing = 3.sp,
                    )
                }
                Row {
                    IconButton(onClick = { copyText(ctx, "Bridge PIN", cfg.bridgePin) }) {
                        Icon(Icons.Rounded.ContentCopy, "Copy PIN", tint = PulseColors.TextPrimary)
                    }
                    OutlinedButton(
                        onClick = { PulseController.regenerateBridgePin() },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text(s.newPin, fontSize = 12.sp, color = PulseColors.TextPrimary)
                    }
                }
            }
            Spacer(Modifier.height(6.dp))
            Text(
                "USB option: adb forward tcp:${cfg.bridgePort} tcp:${cfg.bridgePort} → PC host 127.0.0.1",
                color = PulseColors.TextMuted,
                fontFamily = FontFamily.Monospace,
                fontSize = 10.sp,
            )
        }
        Spacer(Modifier.height(20.dp))
    }
}

@Composable
private fun WatchConnectionStepper(state: PulseUiState) {
    val stages = listOf("BT", "ID", "Link", "Confirm", "Ready")
    val active = if (state.watchConnected) 6 else state.watchStage
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(Color(0x77060B14))
            .border(
                1.dp,
                when {
                    state.watchStageFailed -> PulseColors.Rose.copy(alpha = 0.55f)
                    state.watchConnected -> PulseColors.Emerald.copy(alpha = 0.5f)
                    else -> PulseColors.Cyan.copy(alpha = 0.4f)
                },
                RoundedCornerShape(14.dp),
            )
            .padding(10.dp),
    ) {
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            stages.forEachIndexed { idx, label ->
                val step = idx + 1
                val done = active > step
                val current = active == step
                val failed = current && state.watchStageFailed
                val c = when {
                    failed -> PulseColors.Rose
                    done -> PulseColors.Emerald
                    current -> PulseColors.Cyan
                    else -> PulseColors.TextMuted
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.weight(1f)) {
                    Box(
                        modifier = Modifier
                            .size(22.dp)
                            .clip(CircleShape)
                            .background(c.copy(alpha = if (done || current) 0.22f else 0.08f))
                            .border(1.dp, c, CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (done) {
                            Icon(Icons.Rounded.CheckCircle, null, tint = PulseColors.Emerald, modifier = Modifier.size(14.dp))
                        } else if (failed) {
                            Icon(Icons.Rounded.ErrorOutline, null, tint = PulseColors.Rose, modifier = Modifier.size(14.dp))
                        } else {
                            Text("$step", color = c, fontSize = 10.sp, fontWeight = FontWeight.Bold)
                        }
                    }
                    Spacer(Modifier.height(3.dp))
                    Text(label, color = c, fontSize = 10.sp, maxLines = 1)
                }
            }
        }
        if (state.watchStageDetail.isNotBlank()) {
            Spacer(Modifier.height(8.dp))
            Text(
                state.watchStageDetail,
                color = when {
                    state.watchStageFailed -> PulseColors.Rose
                    state.watchConnected -> PulseColors.Emerald
                    else -> PulseColors.TextPrimary
                },
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
            )
        }
    }
}

// ============================================================================
// Tab 3: VRChat Pro OSC + Chatbox 2.0 + 8-Zone Touch Alerts
// ============================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun VrchatTabScreen(state: PulseUiState, s: Strings) {
    val cfg = state.config
    val haptics = listOf("tap", "double", "soft", "strong", "heartbeat")
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        GlassCard(accentBorder = cfg.oscEnabled) {
            ToggleRow(s.vrchatOsc, cfg.oscEnabled) { en ->
                if (en) PulseController.ensureForegroundService()
                PulseController.updateConfig { it.copy(oscEnabled = en) }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = cfg.oscHost,
                    onValueChange = { v -> PulseController.updateConfig { it.copy(oscHost = v.trim()) } },
                    label = { Text(s.vrchatHost) },
                    singleLine = true,
                    modifier = Modifier.weight(2f),
                )
                OutlinedTextField(
                    value = cfg.oscPort.toString(),
                    onValueChange = { v ->
                        val p = v.filter { it.isDigit() }.toIntOrNull() ?: return@OutlinedTextField
                        PulseController.updateConfig { it.copy(oscPort = p.coerceIn(1, 65535)) }
                    },
                    label = { Text("Port") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
            }
            Spacer(Modifier.height(8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                FilterChip(
                    selected = cfg.oscVrcosc,
                    onClick = { PulseController.updateConfig { it.copy(oscVrcosc = !it.oscVrcosc) } },
                    label = { Text("VRCOSC") },
                )
                FilterChip(
                    selected = cfg.oscNyades,
                    onClick = { PulseController.updateConfig { it.copy(oscNyades = !it.oscNyades) } },
                    label = { Text("Nyades + HeartSpike") },
                )
                FilterChip(
                    selected = cfg.oscClassic,
                    onClick = { PulseController.updateConfig { it.copy(oscClassic = !it.oscClassic) } },
                    label = { Text("Classic HR") },
                )
                FilterChip(
                    selected = cfg.oscDigits,
                    onClick = { PulseController.updateConfig { it.copy(oscDigits = !it.oscDigits) } },
                    label = { Text("Digits") },
                )
            }
            Spacer(Modifier.height(6.dp))
            Text(
                "Sent packets: ${state.oscPacketsSent}" + (state.oscError?.let { " · $it" } ?: ""),
                color = if (state.oscError != null) PulseColors.Rose else PulseColors.TextMuted,
                fontSize = 12.sp,
            )
        }

        // Reactive Chatbox 2.0
        GlassCard {
            ToggleRow(s.chatboxTitle, cfg.oscChatbox) { en ->
                PulseController.updateConfig { it.copy(oscChatbox = en) }
            }
            ToggleRow("Smart zone & AFK status", cfg.oscChatboxSmart) { en ->
                PulseController.updateConfig { it.copy(oscChatboxSmart = en) }
            }
            ToggleRow("Append ♪ Now Playing", cfg.oscChatboxMusic) { en ->
                PulseController.updateConfig { it.copy(oscChatboxMusic = en) }
            }
            OutlinedTextField(
                value = cfg.oscChatboxTpl,
                onValueChange = { v -> PulseController.updateConfig { it.copy(oscChatboxTpl = v) } },
                label = { Text("Template ({beat} {bpm} {zone} {hrv} {spo2} {steps} {delta} {track})") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(6.dp))
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                listOf(
                    "{beat} {bpm} BPM · {zone}",
                    "{beat} {bpm} BPM · HRV {hrv}ms · {spo2}",
                    "{beat} {bpm} ({delta}) · {steps} steps",
                ).forEach { tpl ->
                    FilterChip(
                        selected = cfg.oscChatboxTpl == tpl,
                        onClick = { PulseController.updateConfig { it.copy(oscChatboxTpl = tpl) } },
                        label = { Text(tpl, fontSize = 11.sp) },
                        colors = FilterChipDefaults.filterChipColors(),
                    )
                }
            }
            if (state.oscChatboxPreview.isNotBlank()) {
                Spacer(Modifier.height(6.dp))
                Text("Preview: ${state.oscChatboxPreview}", color = PulseColors.Cyan, fontSize = 12.sp)
            }
        }

        // 8-Zone VRChat Touch Alerts
        GlassCard(accentBorder = cfg.touchEnabled) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.Vibration, null, tint = PulseColors.Rose, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text(s.touchAlerts, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            }
            ToggleRow("Listen UDP :${cfg.touchPort} (LAN ${state.localIp})", cfg.touchEnabled) { en ->
                if (en) PulseController.ensureForegroundService()
                PulseController.updateConfig { it.copy(touchEnabled = en) }
            }
            if (state.lastTouchEvent.isNotBlank()) {
                Text("Last trigger: ${state.lastTouchEvent}", color = PulseColors.Emerald, fontSize = 12.sp)
                Spacer(Modifier.height(6.dp))
            }
            cfg.touchZones.forEach { zone ->
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 4.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(Color(0x550A101E))
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(zone.label, color = PulseColors.TextPrimary, fontWeight = FontWeight.Medium, fontSize = 13.sp)
                        Text(zone.address.removePrefix("/avatar/parameters/"), color = PulseColors.TextMuted, fontSize = 10.sp)
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        StatusPill(
                            text = zone.haptic,
                            color = PulseColors.Violet,
                        )
                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .background(PulseColors.CyanSoft)
                                .clickable {
                                    val next = haptics[(haptics.indexOf(zone.haptic) + 1) % haptics.size]
                                    PulseController.updateConfig { c ->
                                        c.copy(touchZones = c.touchZones.map { if (it.index == zone.index) it.copy(haptic = next) else it })
                                    }
                                }
                                .padding(horizontal = 8.dp, vertical = 4.dp),
                        ) { Text("Pattern", color = PulseColors.Cyan, fontSize = 11.sp) }
                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .background(PulseColors.RoseSoft)
                                .clickable { PulseController.testTouchZone(zone) }
                                .padding(horizontal = 8.dp, vertical = 4.dp),
                        ) { Text("Test", color = PulseColors.Rose, fontSize = 11.sp) }
                        Switch(
                            checked = zone.enabled,
                            onCheckedChange = { en ->
                                PulseController.updateConfig { c ->
                                    c.copy(touchZones = c.touchZones.map { if (it.index == zone.index) it.copy(enabled = en) else it })
                                }
                            },
                        )
                    }
                }
            }
        }
        Spacer(Modifier.height(20.dp))
    }
}
