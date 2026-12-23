package com.nyades.pulse

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Brush
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Router
import androidx.compose.material.icons.rounded.Sensors
import androidx.compose.material.icons.rounded.Watch
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.health.connect.client.PermissionController
import com.nyades.pulse.health.HealthConnectManager
import com.nyades.pulse.service.PulseController
import com.nyades.pulse.ui.BridgeTabScreen
import com.nyades.pulse.ui.HealthHubScreen
import com.nyades.pulse.ui.LiquidBackdrop
import com.nyades.pulse.ui.NyadesPulseTheme
import com.nyades.pulse.ui.PulseColors
import com.nyades.pulse.ui.StatusPill
import com.nyades.pulse.ui.Strings
import com.nyades.pulse.ui.StudioTabScreen
import com.nyades.pulse.ui.VrchatTabScreen
import com.nyades.pulse.ui.WatchTabScreen

class MainActivity : ComponentActivity() {
    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) {
        PulseController.refreshBondedWatches()
    }

    private val healthConnectPermissionLauncher = registerForActivityResult(
        PermissionController.createRequestPermissionResultContract(),
    ) { granted ->
        PulseController.refreshHealthConnectStatus()
        if (granted.isNotEmpty()) {
            PulseController.syncToHealthConnect(silent = false)
        }
    }

    private var hwtReplaceSlotPending = true

    private val photoPickerLauncher = registerForActivityResult(
        ActivityResultContracts.PickVisualMedia(),
    ) { uri ->
        if (uri != null) {
            runCatching {
                contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            PulseController.updateStudioDesign { it.copy(photoUri = uri.toString()) }
        }
    }

    private val hwtPickerLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            PulseController.installHwtFaceFromUri(uri, replaceSlot = hwtReplaceSlotPending)
        }
    }

    private val mp3PickerLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            PulseController.uploadWatchMusicFromUri(uri)
        }
    }

    private val hapPickerLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            PulseController.installWatchHapFromUri(uri)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        PulseController.init(applicationContext)
        requestRuntimePermissions()

        setContent {
            NyadesPulseTheme {
                NyadesPulseRoot(
                    onRequestBtPermissions = { requestRuntimePermissions() },
                    onRequestHealthPermissions = {
                        runCatching {
                            healthConnectPermissionLauncher.launch(HealthConnectManager.REQUIRED_PERMISSIONS)
                        }.onFailure {
                            PulseController.openHealthConnectSettings()
                        }
                    },
                    onPickPhoto = {
                        photoPickerLauncher.launch(
                            PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly),
                        )
                    },
                    onPickHwt = { replaceSlot ->
                        hwtReplaceSlotPending = replaceSlot
                        hwtPickerLauncher.launch(arrayOf("*/*"))
                    },
                    onPickMp3 = {
                        mp3PickerLauncher.launch(arrayOf("audio/mpeg", "audio/*"))
                    },
                    onPickHap = {
                        hapPickerLauncher.launch(arrayOf("*/*"))
                    },
                    onExportCsv = {
                        PulseController.exportCsvShareIntent()?.let { share ->
                            startActivity(Intent.createChooser(share, "Export Nyades Pulse Health CSV"))
                        }
                    },
                    onShareIntent = { intent, title ->
                        startActivity(Intent.createChooser(intent, title))
                    },
                )
            }
        }
    }

    override fun onResume() {
        super.onResume()
        PulseController.refreshHealthConnectStatus()
        PulseController.refreshBatteryOptimizationState()
        if (PulseController.state.value.config.bridgeEnabled) {
            PulseController.ensureForegroundService()
        }
    }

    private fun requestRuntimePermissions() {
        val perms = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            perms.add(Manifest.permission.BLUETOOTH_CONNECT)
            perms.add(Manifest.permission.BLUETOOTH_SCAN)
        } else {
            perms.add(Manifest.permission.ACCESS_FINE_LOCATION)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            perms.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        permissionLauncher.launch(perms.toTypedArray())
    }
}

private data class NavTab(val title: String, val icon: ImageVector)

@Composable
private fun NyadesPulseRoot(
    onRequestBtPermissions: () -> Unit,
    onRequestHealthPermissions: () -> Unit,
    onPickPhoto: () -> Unit,
    onPickHwt: (Boolean) -> Unit,
    onPickMp3: () -> Unit,
    onPickHap: () -> Unit,
    onExportCsv: () -> Unit,
    onShareIntent: (Intent, String) -> Unit,
) {
    val state by PulseController.state.collectAsState()
    val s = Strings(state.config.language == "ru")
    var selectedTab by rememberSaveable { mutableIntStateOf(0) }
    val tabs = listOf(
        NavTab(s.tabPulse, Icons.Rounded.Favorite),
        NavTab(s.tabBridge, Icons.Rounded.Router),
        NavTab(s.tabVrchat, Icons.Rounded.Sensors),
        NavTab(s.tabStudio, Icons.Rounded.Brush),
        NavTab(s.tabWatch, Icons.Rounded.Watch),
    )

    LiquidBackdrop {
        Scaffold(
            containerColor = Color.Transparent,
            topBar = {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .statusBarsPadding()
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(Icons.Rounded.Favorite, null, tint = PulseColors.Rose, modifier = Modifier.size(22.dp))
                            Spacer(Modifier.width(8.dp))
                            Text(
                                "Nyades Pulse",
                                color = PulseColors.TextPrimary,
                                fontWeight = FontWeight.Bold,
                                fontSize = 19.sp,
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            if (state.bridgeRunning) {
                                StatusPill(
                                    text = if (state.bridgeClientIp != null) "PC ON" else "Bridge",
                                    color = if (state.bridgeClientIp != null) PulseColors.Emerald else PulseColors.Cyan,
                                )
                            }
                            if (state.bpm > 0) {
                                StatusPill("${state.bpm} BPM", PulseColors.Rose)
                            }
                        }
                    }
                    if (state.lastNotice.isNotBlank()) {
                        Box(
                            modifier = Modifier
                                .padding(top = 6.dp)
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(10.dp))
                                .background(Color(0x88101829))
                                .border(1.dp, Color(0x2838BDF8), RoundedCornerShape(10.dp))
                                .padding(horizontal = 10.dp, vertical = 5.dp),
                        ) {
                            Text(
                                state.lastNotice,
                                color = PulseColors.Cyan,
                                fontSize = 11.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            },
            bottomBar = {
                NavigationBar(
                    modifier = Modifier
                        .navigationBarsPadding()
                        .padding(horizontal = 12.dp, vertical = 8.dp)
                        .clip(RoundedCornerShape(24.dp))
                        .border(1.dp, PulseColors.GlassRim, RoundedCornerShape(24.dp)),
                    containerColor = PulseColors.GlassElevated,
                    tonalElevation = 0.dp,
                ) {
                    tabs.forEachIndexed { idx, tab ->
                        NavigationBarItem(
                            selected = selectedTab == idx,
                            onClick = { selectedTab = idx },
                            icon = { Icon(tab.icon, contentDescription = tab.title) },
                            label = { Text(tab.title, fontSize = 10.sp, maxLines = 1) },
                            colors = NavigationBarItemDefaults.colors(
                                selectedIconColor = PulseColors.Cyan,
                                selectedTextColor = PulseColors.Cyan,
                                indicatorColor = PulseColors.CyanSoft,
                                unselectedIconColor = PulseColors.TextMuted,
                                unselectedTextColor = PulseColors.TextMuted,
                            ),
                        )
                    }
                }
            },
        ) { innerPadding ->
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(innerPadding),
            ) {
                when (selectedTab) {
                    0 -> HealthHubScreen(state, s, onRequestHealthPermissions, onExportCsv, onShareIntent)
                    1 -> BridgeTabScreen(state, s, onRequestBtPermissions)
                    2 -> VrchatTabScreen(state, s)
                    3 -> StudioTabScreen(state, s, onPickPhoto, onPickHwt)
                    else -> WatchTabScreen(state, s, onPickMp3, onPickHap)
                }
            }
        }
    }
}
