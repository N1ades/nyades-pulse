package com.nyades.pulse.ui

import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.Image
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
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Alarm
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.NotificationsActive
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.Watch
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.nyades.pulse.service.PulseController
import com.nyades.pulse.service.PulseUiState
import com.nyades.pulse.studio.StudioRenderer
import com.nyades.pulse.studio.StudioStylePreset
import com.nyades.pulse.watch.WatchAlarmModel

// ============================================================================
// Tab 4: Screen Studio & Watch Faces
// ============================================================================

@Composable
fun StudioTabScreen(state: PulseUiState, s: Strings, onPickPhoto: () -> Unit) {
    val ctx = LocalContext.current
    val design = state.studioDesign
    val previewBmp = remember(design) {
        StudioRenderer.renderWatchBitmap(ctx, design, 204, 240)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        GlassCard(accentBorder = true) {
            Text(s.studioTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
            Spacer(Modifier.height(12.dp))

            // Watch D3 rounded preview bezel
            Box(
                modifier = Modifier
                    .align(Alignment.CenterHorizontally)
                    .size(width = 176.dp, height = 206.dp)
                    .clip(RoundedCornerShape(36.dp))
                    .border(3.dp, PulseColors.GlassRimAccent, RoundedCornerShape(36.dp)),
                contentAlignment = Alignment.Center,
            ) {
                Image(
                    bitmap = previewBmp.asImageBitmap(),
                    contentDescription = "Watch D3 Preview",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
                // Mock watch clock overlay matching Watch D3 native top clock
                Column(
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(top = 20.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text("10:08", color = Color.White, fontSize = 34.sp, fontWeight = FontWeight.Bold)
                    Text("♥ ${if (state.bpm > 0) state.bpm else 74}   ${state.battery ?: 92}%", color = Color(0xDDFFFFFF), fontSize = 11.sp)
                }
            }

            Spacer(Modifier.height(12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(
                    onClick = onPickPhoto,
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Icon(Icons.Rounded.Image, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(s.pickPhoto, fontWeight = FontWeight.SemiBold)
                }
                if (design.photoUri != null) {
                    OutlinedButton(
                        onClick = { PulseController.updateStudioDesign { it.copy(photoUri = null) } },
                        shape = RoundedCornerShape(14.dp),
                    ) { Text(s.clearPhoto, color = PulseColors.TextPrimary) }
                }
            }

            Spacer(Modifier.height(10.dp))
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                StudioStylePreset.entries.forEach { preset ->
                    FilterChip(
                        selected = design.preset == preset,
                        onClick = { PulseController.updateStudioDesign { it.copy(preset = preset) } },
                        label = { Text(preset.label) },
                    )
                }
            }

            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Accent", color = PulseColors.TextSecondary, fontSize = 12.sp)
                listOf("#38BDF8", "#34D399", "#FB7185", "#A78BFA", "#FBBF24").forEach { hex ->
                    val c = Color(android.graphics.Color.parseColor(hex))
                    Box(
                        modifier = Modifier
                            .size(28.dp)
                            .clip(CircleShape)
                            .background(c)
                            .border(
                                width = if (design.accentHex == hex) 2.5.dp else 1.dp,
                                color = if (design.accentHex == hex) Color.White else Color(0x44FFFFFF),
                                shape = CircleShape,
                            )
                            .clickable { PulseController.updateStudioDesign { it.copy(accentHex = hex) } },
                    )
                }
            }

            Spacer(Modifier.height(8.dp))
            Text("Background dim: ${design.dimPct}%", color = PulseColors.TextSecondary, fontSize = 12.sp)
            Slider(
                value = design.dimPct.toFloat(),
                onValueChange = { v -> PulseController.updateStudioDesign { it.copy(dimPct = v.toInt()) } },
                valueRange = 0f..75f,
            )

            OutlinedTextField(
                value = design.caption,
                onValueChange = { v -> PulseController.updateStudioDesign { it.copy(caption = v.take(24)) } },
                label = { Text("Bottom caption (optional)") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(10.dp))

            if (state.transferPct > 0) {
                Text("${state.transferLabel} (${state.transferPct}%)", color = PulseColors.Cyan, fontSize = 12.sp)
                Spacer(Modifier.height(4.dp))
                LinearProgressIndicator(
                    progress = { state.transferPct / 100f },
                    modifier = Modifier.fillMaxWidth(),
                    color = PulseColors.Cyan,
                )
                Spacer(Modifier.height(8.dp))
            }

            Button(
                onClick = { PulseController.pushStudioToWatch() },
                enabled = state.watchConnected && state.transferPct == 0,
                modifier = Modifier.fillMaxWidth(),
                colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Emerald, contentColor = Color(0xFF04131E)),
                shape = RoundedCornerShape(14.dp),
            ) {
                Icon(Icons.Rounded.Watch, null, Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.pushToWatch, fontWeight = FontWeight.Bold)
            }
        }

        // Installed Watch Faces
        GlassCard {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(s.installedFaces, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
                IconButton(onClick = { PulseController.refreshFaces() }) {
                    Icon(Icons.Rounded.Refresh, s.refresh, tint = PulseColors.Cyan)
                }
            }
            if (state.faces.isEmpty()) {
                Text("Connect Watch D3 and tap Refresh to manage watch faces.", color = PulseColors.TextMuted, fontSize = 12.sp)
            } else {
                state.faces.forEach { f ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 4.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(Color(0x550A101E))
                            .padding(10.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(f.title, color = PulseColors.TextPrimary, fontWeight = FontWeight.Medium, fontSize = 13.sp)
                            Text(if (f.active) "ACTIVE" else f.version, color = if (f.active) PulseColors.Emerald else PulseColors.TextMuted, fontSize = 11.sp)
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            if (!f.active) {
                                OutlinedButton(
                                    onClick = { PulseController.activateFace(f) },
                                    shape = RoundedCornerShape(10.dp),
                                ) { Text("Use", fontSize = 11.sp, color = PulseColors.Cyan) }
                                IconButton(onClick = { PulseController.deleteFace(f) }) {
                                    Icon(Icons.Rounded.Delete, "Delete", tint = PulseColors.Rose, modifier = Modifier.size(18.dp))
                                }
                            }
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(20.dp))
    }
}

// ============================================================================
// Tab 5: Watch Controls, Notifications, Weather, Alarms & Settings
// ============================================================================

@Composable
fun WatchTabScreen(state: PulseUiState, s: Strings) {
    val ctx = LocalContext.current
    val cfg = state.config
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Quick Actions
        GlassCard {
            Text(s.quickActions, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            Spacer(Modifier.height(10.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(
                    onClick = { PulseController.findWatch(true) },
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Icon(Icons.Rounded.NotificationsActive, null, Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text(s.findWatch, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                }
                OutlinedButton(
                    onClick = { PulseController.findWatch(false) },
                    shape = RoundedCornerShape(14.dp),
                ) { Text(s.stopRing, color = PulseColors.Rose) }
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = { PulseController.syncTime() },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Icon(Icons.Rounded.Schedule, null, Modifier.size(16.dp), tint = PulseColors.Cyan)
                    Spacer(Modifier.width(4.dp))
                    Text(s.syncTime, color = PulseColors.TextPrimary, fontSize = 13.sp)
                }
                OutlinedButton(
                    onClick = { PulseController.syncHealth() },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp),
                ) { Text(s.syncHealth, color = PulseColors.TextPrimary, fontSize = 13.sp) }
            }
        }

        // Phone Notifications -> Watch D3
        GlassCard {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.Notifications, null, tint = PulseColors.Amber, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.phoneNotifs, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            }
            ToggleRow(s.phoneNotifs, cfg.notifMirrorEnabled) { en ->
                PulseController.updateConfig { it.copy(notifMirrorEnabled = en) }
            }
            ToggleRow(s.messengersOnly, cfg.notifMessengersOnly) { en ->
                PulseController.updateConfig { it.copy(notifMessengersOnly = en) }
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = {
                        runCatching { ctx.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) }
                    },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp),
                ) { Text(s.grantNotifAccess, fontSize = 12.sp, color = PulseColors.Cyan) }
                Button(
                    onClick = { PulseController.sendTestNotification() },
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.CyanSoft, contentColor = PulseColors.Cyan),
                    shape = RoundedCornerShape(14.dp),
                ) { Text(s.testNotif, fontSize = 12.sp) }
            }
        }

        // Live Weather (Open-Meteo)
        GlassCard {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.Cloud, null, tint = PulseColors.Cyan, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.weatherTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(
                    value = cfg.weatherCity,
                    onValueChange = { v -> PulseController.updateConfig { it.copy(weatherCity = v) } },
                    label = { Text("City") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                Button(
                    onClick = { PulseController.fetchAndPushWeather() },
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                    shape = RoundedCornerShape(14.dp),
                ) { Text(s.pushWeather, fontWeight = FontWeight.SemiBold) }
            }
            if (state.lastWeather.isNotBlank()) {
                Spacer(Modifier.height(6.dp))
                Text(state.lastWeather, color = PulseColors.Emerald, fontSize = 12.sp)
            }
        }

        // Watch Alarms (up to 5)
        GlassCard {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.Alarm, null, tint = PulseColors.Violet, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(s.alarmsTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
                }
                Row {
                    IconButton(onClick = { PulseController.refreshAlarms() }) {
                        Icon(Icons.Rounded.Refresh, s.refresh, tint = PulseColors.Cyan)
                    }
                    if (state.alarms.size < 5) {
                        OutlinedButton(
                            onClick = {
                                val next = state.alarms + WatchAlarmModel(
                                    index = state.alarms.size + 1,
                                    enabled = true,
                                    hour = 7,
                                    minute = 30,
                                    repeat = 0x1F,
                                    name = "Pulse",
                                )
                                PulseController.addOrSaveAlarms(next)
                            },
                            shape = RoundedCornerShape(12.dp),
                        ) { Text("+ 07:30", fontSize = 11.sp, color = PulseColors.TextPrimary) }
                    }
                }
            }
            if (state.alarms.isEmpty()) {
                Text("No watch alarms loaded yet.", color = PulseColors.TextMuted, fontSize = 12.sp)
            } else {
                state.alarms.forEachIndexed { idx, alarm ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 4.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(Color(0x550A101E))
                            .padding(horizontal = 12.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column {
                            Text("%02d:%02d".format(alarm.hour, alarm.minute), color = PulseColors.TextPrimary, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                            Text(alarm.name.ifBlank { "Alarm #${idx + 1}" }, color = PulseColors.TextMuted, fontSize = 11.sp)
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Switch(
                                checked = alarm.enabled,
                                onCheckedChange = { en ->
                                    val updated = state.alarms.mapIndexed { i, a -> if (i == idx) a.copy(enabled = en) else a }
                                    PulseController.addOrSaveAlarms(updated)
                                },
                            )
                            IconButton(onClick = {
                                val updated = state.alarms.filterIndexed { i, _ -> i != idx }
                                PulseController.addOrSaveAlarms(updated)
                            }) {
                                Icon(Icons.Rounded.Delete, "Remove", tint = PulseColors.Rose, modifier = Modifier.size(18.dp))
                            }
                        }
                    }
                }
            }
        }

        // Language & Rust Core Info
        GlassCard {
            Text(s.languageLabel, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = cfg.language != "ru",
                    onClick = { PulseController.updateConfig { it.copy(language = "en") } },
                    label = { Text("English") },
                )
                FilterChip(
                    selected = cfg.language == "ru",
                    onClick = { PulseController.updateConfig { it.copy(language = "ru") } },
                    label = { Text("Русский") },
                )
            }
            Spacer(Modifier.height(10.dp))
            Text(
                "Core: ${state.rustVersion} · ARM64 16KB Ready",
                color = PulseColors.TextMuted,
                fontSize = 11.sp,
            )
        }
        Spacer(Modifier.height(20.dp))
    }
}
