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
import androidx.compose.material.icons.rounded.Apps
import androidx.compose.material.icons.rounded.CameraAlt
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.FolderZip
import androidx.compose.material.icons.rounded.HealthAndSafety
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.NotificationsActive
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Quickreply
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.Watch
import androidx.compose.material3.AlertDialog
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
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardType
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
fun StudioTabScreen(
    state: PulseUiState,
    s: Strings,
    onPickPhoto: () -> Unit,
    onPickHwt: (Boolean) -> Unit,
) {
    val ctx = LocalContext.current
    val design = state.studioDesign
    var hwtReplaceSlot by remember { mutableStateOf(true) }
    val hasReplaceable = state.faces.any { it.replaceable }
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

        // Custom .hwt Watch Face Installer
        GlassCard {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.FolderZip, null, tint = PulseColors.Violet, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.hwtTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            }
            Spacer(Modifier.height(4.dp))
            Text(s.hwtHint, color = PulseColors.TextMuted, fontSize = 11.sp, lineHeight = 15.sp)
            ToggleRow(
                label = s.hwtReplaceSlot,
                subtitle = if (hasReplaceable) {
                    if (s.ru) "Найден заменяемый Store-слот на часах" else "Replaceable Store slot detected on watch"
                } else {
                    if (s.ru) "Store-слот не найден (скачайте 1 бесплатный циферблат)" else "No Store slot found yet (download 1 free face)"
                },
                checked = hwtReplaceSlot,
                onCheckedChange = { hwtReplaceSlot = it },
            )
            Spacer(Modifier.height(8.dp))
            Button(
                onClick = { onPickHwt(hwtReplaceSlot) },
                enabled = state.watchConnected && state.transferPct == 0,
                modifier = Modifier.fillMaxWidth(),
                colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Violet, contentColor = Color.White),
                shape = RoundedCornerShape(14.dp),
            ) {
                Icon(Icons.Rounded.FolderZip, null, Modifier.size(17.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.hwtPickBtn, fontWeight = FontWeight.Bold)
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
fun WatchTabScreen(
    state: PulseUiState,
    s: Strings,
    onPickMp3: () -> Unit,
    onPickHap: () -> Unit,
) {
    val ctx = LocalContext.current
    val cfg = state.config
    var showAddAlarm by remember { mutableStateOf(false) }
    var dndStartTxt by remember(cfg.watchDndStartHour, cfg.watchDndStartMin) {
        mutableStateOf("%02d:%02d".format(cfg.watchDndStartHour, cfg.watchDndStartMin))
    }
    var dndEndTxt by remember(cfg.watchDndEndHour, cfg.watchDndEndMin) {
        mutableStateOf("%02d:%02d".format(cfg.watchDndEndHour, cfg.watchDndEndMin))
    }
    var repliesDraft by remember(cfg.watchQuickReplies) {
        mutableStateOf(cfg.watchQuickReplies.joinToString("\n"))
    }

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

        // Everyday Watch Controls: Raise Wrist to Wake, DND Schedule, Remote Camera Shutter
        GlassCard(accentBorder = state.watchConnected) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.CameraAlt, null, tint = PulseColors.Cyan, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.everydayTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            }
            Spacer(Modifier.height(6.dp))
            ToggleRow(
                label = s.raiseToWake,
                checked = cfg.watchRaiseToWake,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.toggleWatchRaiseToWake(it) },
            )
            ToggleRow(
                label = s.cameraRemote,
                subtitle = s.cameraRemoteSub,
                checked = cfg.watchCameraRemote,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.toggleWatchCameraRemote(it) },
            )
            ToggleRow(
                label = s.dndTitle,
                checked = cfg.watchDndEnabled,
                enabled = state.watchConnected,
                onCheckedChange = { en -> PulseController.applyWatchDnd(enabled = en) },
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedTextField(
                    value = dndStartTxt,
                    onValueChange = { dndStartTxt = it.take(5) },
                    label = { Text(if (s.ru) "Начало" else "Start") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                OutlinedTextField(
                    value = dndEndTxt,
                    onValueChange = { dndEndTxt = it.take(5) },
                    label = { Text(if (s.ru) "Конец" else "End") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                OutlinedButton(
                    onClick = {
                        val sp = dndStartTxt.split(":")
                        val ep = dndEndTxt.split(":")
                        val sh = sp.getOrNull(0)?.toIntOrNull() ?: cfg.watchDndStartHour
                        val sm = sp.getOrNull(1)?.toIntOrNull() ?: cfg.watchDndStartMin
                        val eh = ep.getOrNull(0)?.toIntOrNull() ?: cfg.watchDndEndHour
                        val em = ep.getOrNull(1)?.toIntOrNull() ?: cfg.watchDndEndMin
                        PulseController.applyWatchDnd(true, sh, sm, eh, em)
                    },
                    enabled = state.watchConnected,
                    shape = RoundedCornerShape(12.dp),
                ) { Text(s.dndApply, fontSize = 11.sp, color = PulseColors.Cyan) }
            }
        }

        // Watch Onboard Music Manager (0x25 + 0x28 MP3 upload)
        GlassCard {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.weight(1f)) {
                    Icon(Icons.Rounded.LibraryMusic, null, tint = PulseColors.Emerald, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(6.dp))
                    Column {
                        Text(s.watchMusicTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1)
                        Text(
                            "${state.watchSongs.size} ${if (s.ru) "трек." else "tracks"} · ${state.watchMusicFreeMb} MB free",
                            color = PulseColors.TextMuted,
                            fontSize = 11.sp,
                        )
                    }
                }
                IconButton(onClick = { PulseController.refreshWatchMusic() }, enabled = state.watchConnected) {
                    Icon(Icons.Rounded.Refresh, s.refresh, tint = PulseColors.Cyan)
                }
            }
            Spacer(Modifier.height(6.dp))
            OutlinedButton(
                onClick = onPickMp3,
                enabled = state.watchConnected && state.transferPct == 0,
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(12.dp),
            ) { Text(s.uploadMp3, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = PulseColors.Emerald) }
            if (state.transferPct > 0 && state.transferLabel.isNotBlank()) {
                Spacer(Modifier.height(6.dp))
                Text("${state.transferLabel} (${state.transferPct}%)", color = PulseColors.Cyan, fontSize = 11.sp)
                LinearProgressIndicator(progress = { state.transferPct / 100f }, modifier = Modifier.fillMaxWidth(), color = PulseColors.Cyan)
            }
            Spacer(Modifier.height(6.dp))
            if (state.watchSongs.isEmpty()) {
                Text(
                    if (s.ru) "Подключите часы и загрузите MP3-файлы прямо в память Watch D3." else "Connect Watch D3 and upload MP3 tracks directly to onboard watch storage.",
                    color = PulseColors.TextMuted,
                    fontSize = 12.sp,
                )
            } else {
                state.watchSongs.forEach { song ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 3.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(Color(0x550A101E))
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(song.title, color = PulseColors.TextPrimary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                            if (song.artist.isNotBlank()) {
                                Text(song.artist, color = PulseColors.TextMuted, fontSize = 11.sp)
                            }
                        }
                        IconButton(onClick = { PulseController.deleteWatchMusic(song.id) }) {
                            Icon(Icons.Rounded.Delete, "Delete", tint = PulseColors.Rose, modifier = Modifier.size(18.dp))
                        }
                    }
                }
            }
        }

        // Watch Apps Manager (0x2A + 0x28 .hap install)
        GlassCard {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.weight(1f)) {
                    Icon(Icons.Rounded.Apps, null, tint = PulseColors.Violet, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(6.dp))
                    Column {
                        Text(s.watchAppsTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1)
                        if (state.watchAppOsInfo.isNotBlank()) {
                            Text(state.watchAppOsInfo, color = PulseColors.TextMuted, fontSize = 11.sp, maxLines = 1)
                        }
                    }
                }
                IconButton(onClick = { PulseController.refreshWatchApps() }, enabled = state.watchConnected) {
                    Icon(Icons.Rounded.Refresh, s.refresh, tint = PulseColors.Cyan)
                }
            }
            Spacer(Modifier.height(6.dp))
            OutlinedButton(
                onClick = onPickHap,
                enabled = state.watchConnected && state.transferPct == 0,
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(12.dp),
            ) { Text(s.installHap, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = PulseColors.Violet) }
            Spacer(Modifier.height(6.dp))
            if (state.watchApps.isEmpty()) {
                Text(
                    if (s.ru) "Нет сторонних приложений (нажмите Обновить или установите .hap)." else "No watch apps loaded yet (tap Refresh or install a .hap package).",
                    color = PulseColors.TextMuted,
                    fontSize = 12.sp,
                )
            } else {
                state.watchApps.forEach { app ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 3.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(Color(0x550A101E))
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(app.name.ifBlank { app.packageName }, color = PulseColors.TextPrimary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                            Text("${app.packageName} · v${app.version}", color = PulseColors.TextMuted, fontSize = 10.sp)
                        }
                        IconButton(onClick = { PulseController.uninstallWatchApp(app.packageName) }) {
                            Icon(Icons.Rounded.Delete, "Uninstall", tint = PulseColors.Rose, modifier = Modifier.size(18.dp))
                        }
                    }
                }
            }
        }

        // Watch Quick Replies (0x34/0x01 hw.unitedevice.smsquick)
        GlassCard {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.Quickreply, null, tint = PulseColors.Amber, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(s.quickRepliesTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
                }
                IconButton(onClick = { PulseController.queryWatchQuickReplies() }, enabled = state.watchConnected) {
                    Icon(Icons.Rounded.Refresh, s.refresh, tint = PulseColors.Cyan)
                }
            }
            Spacer(Modifier.height(6.dp))
            OutlinedTextField(
                value = repliesDraft,
                onValueChange = { repliesDraft = it },
                label = { Text(s.quickRepliesHint) },
                minLines = 3,
                maxLines = 6,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            Button(
                onClick = {
                    val lines = repliesDraft.lines().map { it.trim() }.filter { it.isNotEmpty() }
                    PulseController.saveWatchQuickReplies(lines)
                },
                enabled = state.watchConnected,
                modifier = Modifier.fillMaxWidth(),
                colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                shape = RoundedCornerShape(14.dp),
            ) { Text(s.saveQuickReplies, fontWeight = FontWeight.Bold) }
        }

        // 1. Watch D3 Background Optical & Contact Sensors (each toggle sends ONLY its own command immediately!)
        GlassCard(accentBorder = state.watchConnected) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.HealthAndSafety, null, tint = PulseColors.Emerald, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.sensorsTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            }
            Spacer(Modifier.height(4.dp))
            Text(s.sensorsHint, color = PulseColors.TextMuted, fontSize = 11.sp, lineHeight = 15.sp)
            Spacer(Modifier.height(6.dp))
            ToggleRow(
                label = s.sensorAutoHr,
                subtitle = s.sensorAutoHrSub,
                checked = cfg.watchAutoHr,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.toggleWatchAutoHr(it) },
            )
            ToggleRow(
                label = s.sensorTruSleep,
                subtitle = s.sensorTruSleepSub,
                checked = cfg.watchTruSleep,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.toggleWatchTruSleep(it) },
            )
            ToggleRow(
                label = s.sensorAutoSpo2,
                subtitle = s.sensorAutoSpo2Sub,
                checked = cfg.watchAutoSpo2,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.toggleWatchAutoSpo2(it) },
            )
            ToggleRow(
                label = s.sensorAutoStress,
                subtitle = s.sensorAutoStressSub,
                checked = cfg.watchAutoStress,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.toggleWatchAutoStress(it) },
            )
            ToggleRow(
                label = s.sensorSkinTemp,
                subtitle = s.sensorSkinTempSub,
                checked = cfg.watchAutoSkinTemp,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.toggleWatchAutoSkinTemp(it) },
            )
        }

        // 2. Separate Card: Health Alerts & Daily Step Goal (each control sends ONLY its own command!)
        GlassCard {
            Text(s.alertsCardTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            Spacer(Modifier.height(4.dp))
            ToggleRow(
                label = "${s.sensorHighHr} (${cfg.watchHighHrBpm} BPM)",
                checked = cfg.watchHighHrAlert,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.setWatchHighHrAlert(it) },
            )
            if (cfg.watchHighHrAlert) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Slider(
                        value = cfg.watchHighHrBpm.toFloat(),
                        onValueChange = { v -> PulseController.updateConfig { it.copy(watchHighHrBpm = v.toInt()) } },
                        valueRange = 100f..180f,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedButton(
                        onClick = { PulseController.setWatchHighHrAlert(true, cfg.watchHighHrBpm) },
                        enabled = state.watchConnected,
                        shape = RoundedCornerShape(10.dp),
                    ) { Text(s.saveThreshold, fontSize = 11.sp, color = PulseColors.Cyan) }
                }
            }
            ToggleRow(
                label = "${s.sensorLowHr} (${cfg.watchLowHrBpm} BPM)",
                checked = cfg.watchLowHrAlert,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.setWatchLowHrAlert(it) },
            )
            if (cfg.watchLowHrAlert) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Slider(
                        value = cfg.watchLowHrBpm.toFloat(),
                        onValueChange = { v -> PulseController.updateConfig { it.copy(watchLowHrBpm = v.toInt()) } },
                        valueRange = 40f..70f,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedButton(
                        onClick = { PulseController.setWatchLowHrAlert(true, cfg.watchLowHrBpm) },
                        enabled = state.watchConnected,
                        shape = RoundedCornerShape(10.dp),
                    ) { Text(s.saveThreshold, fontSize = 11.sp, color = PulseColors.Cyan) }
                }
            }
            ToggleRow(
                label = "${s.sensorLowSpo2} (${cfg.watchLowSpo2Pct}%)",
                checked = cfg.watchLowSpo2Alert,
                enabled = state.watchConnected,
                onCheckedChange = { PulseController.setWatchLowSpo2Alert(it) },
            )
            if (cfg.watchLowSpo2Alert) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Slider(
                        value = cfg.watchLowSpo2Pct.toFloat(),
                        onValueChange = { v -> PulseController.updateConfig { it.copy(watchLowSpo2Pct = v.toInt()) } },
                        valueRange = 75f..95f,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedButton(
                        onClick = { PulseController.setWatchLowSpo2Alert(true, cfg.watchLowSpo2Pct) },
                        enabled = state.watchConnected,
                        shape = RoundedCornerShape(10.dp),
                    ) { Text(s.saveThreshold, fontSize = 11.sp, color = PulseColors.Cyan) }
                }
            }
            Spacer(Modifier.height(6.dp))
            Text("${s.stepGoalLabel}: ${cfg.watchStepGoal}", color = PulseColors.TextSecondary, fontSize = 12.sp)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Slider(
                    value = cfg.watchStepGoal.toFloat(),
                    onValueChange = { v ->
                        val rounded = ((v.toInt() + 250) / 500) * 500
                        PulseController.updateConfig { it.copy(watchStepGoal = rounded.coerceIn(2000, 30000)) }
                    },
                    valueRange = 2000f..30000f,
                    modifier = Modifier.weight(1f),
                )
                OutlinedButton(
                    onClick = { PulseController.saveWatchStepGoal(cfg.watchStepGoal) },
                    enabled = state.watchConnected,
                    shape = RoundedCornerShape(10.dp),
                ) { Text(s.saveThreshold, fontSize = 11.sp, color = PulseColors.Emerald) }
            }
        }

        // Body Profile & Watch Units
        GlassCard {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.Person, null, tint = PulseColors.Cyan, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(6.dp))
                Text(s.profileTitle, color = PulseColors.TextPrimary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = cfg.watchHeightCm.toString(),
                    onValueChange = { v -> v.toIntOrNull()?.let { h -> PulseController.updateConfig { it.copy(watchHeightCm = h.coerceIn(100, 230)) } } },
                    label = { Text(if (s.ru) "Рост см" else "Height cm") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                OutlinedTextField(
                    value = cfg.watchWeightKg.toString(),
                    onValueChange = { v -> v.toIntOrNull()?.let { w -> PulseController.updateConfig { it.copy(watchWeightKg = w.coerceIn(30, 220)) } } },
                    label = { Text(if (s.ru) "Вес кг" else "Weight kg") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                OutlinedTextField(
                    value = cfg.watchAge.toString(),
                    onValueChange = { v -> v.toIntOrNull()?.let { a -> PulseController.updateConfig { it.copy(watchAge = a.coerceIn(10, 110)) } } },
                    label = { Text(if (s.ru) "Возраст" else "Age") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = cfg.watchMale,
                    onClick = { PulseController.updateConfig { it.copy(watchMale = true) } },
                    label = { Text(if (s.ru) "Муж" else "Male") },
                )
                FilterChip(
                    selected = !cfg.watchMale,
                    onClick = { PulseController.updateConfig { it.copy(watchMale = false) } },
                    label = { Text(if (s.ru) "Жен" else "Female") },
                )
                FilterChip(
                    selected = !cfg.watchImperial,
                    onClick = { PulseController.updateConfig { it.copy(watchImperial = false) } },
                    label = { Text("Metric") },
                )
                FilterChip(
                    selected = cfg.watchImperial,
                    onClick = { PulseController.updateConfig { it.copy(watchImperial = true) } },
                    label = { Text("Imperial") },
                )
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = { PulseController.applyUserProfile() },
                    enabled = state.watchConnected,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(12.dp),
                ) { Text(s.applyProfile, color = PulseColors.Cyan, fontSize = 12.sp) }
                OutlinedButton(
                    onClick = { PulseController.applyWatchLanguage() },
                    enabled = state.watchConnected,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(12.dp),
                ) { Text(s.applyWatchLang, color = PulseColors.TextPrimary, fontSize = 12.sp) }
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
                            onClick = { showAddAlarm = true },
                            shape = RoundedCornerShape(12.dp),
                        ) { Text(s.addAlarm, fontSize = 11.sp, color = PulseColors.TextPrimary) }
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

    if (showAddAlarm) {
        var hourTxt by remember { mutableStateOf("07") }
        var minTxt by remember { mutableStateOf("30") }
        var labelTxt by remember { mutableStateOf("Wake up") }
        var repeatMode by remember { mutableStateOf(0x1F) } // Mon-Fri
        AlertDialog(
            onDismissRequest = { showAddAlarm = false },
            containerColor = PulseColors.GlassElevated,
            title = { Text(s.addAlarm.removePrefix("+ "), color = PulseColors.TextPrimary, fontWeight = FontWeight.Bold) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(
                            value = hourTxt,
                            onValueChange = { hourTxt = it.filter(Char::isDigit).take(2) },
                            label = { Text("HH") },
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                        OutlinedTextField(
                            value = minTxt,
                            onValueChange = { minTxt = it.filter(Char::isDigit).take(2) },
                            label = { Text("MM") },
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        listOf(0 to (if (s.ru) "1 раз" else "Once"), 0x1F to (if (s.ru) "Будни" else "Weekdays"), 0x7F to (if (s.ru) "Каждый день" else "Daily")).forEach { (mask, lbl) ->
                            FilterChip(
                                selected = repeatMode == mask,
                                onClick = { repeatMode = mask },
                                label = { Text(lbl, fontSize = 11.sp) },
                            )
                        }
                    }
                    OutlinedTextField(
                        value = labelTxt,
                        onValueChange = { labelTxt = it.take(24) },
                        label = { Text(if (s.ru) "Название" else "Label") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        val h = (hourTxt.toIntOrNull() ?: 7).coerceIn(0, 23)
                        val m = (minTxt.toIntOrNull() ?: 30).coerceIn(0, 59)
                        val next = state.alarms + WatchAlarmModel(
                            index = state.alarms.size + 1,
                            enabled = true,
                            hour = h,
                            minute = m,
                            repeat = repeatMode,
                            name = labelTxt.ifBlank { "Pulse" },
                        )
                        PulseController.addOrSaveAlarms(next)
                        showAddAlarm = false
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = PulseColors.Cyan, contentColor = Color(0xFF04131E)),
                ) { Text(s.bpSave, fontWeight = FontWeight.Bold) }
            },
            dismissButton = {
                TextButton(onClick = { showAddAlarm = false }) { Text(s.cancel, color = PulseColors.TextSecondary) }
            },
        )
    }
}
