package com.nyades.pulse.data

import android.content.Context
import android.content.SharedPreferences
import com.nyades.pulse.NativeCore
import java.security.SecureRandom

data class TouchZoneConfig(
    val index: Int,
    val label: String,
    val enabled: Boolean,
    val address: String,
    val haptic: String,
)

data class PulseConfig(
    val language: String = "en",
    val deviceMode: String = "huawei", // "huawei" | "ble"
    val watchMac: String = "",
    val watchName: String = "",
    val bleAddress: String = "",
    val bleName: String = "",
    val huaweiId: String = "",
    val deviceId: String = "",
    val watchAutoConnect: Boolean = false,
    val liveHrEnabled: Boolean = false,
    val liveHrActiveRri: Boolean = false,
    val bridgeEnabled: Boolean = true,
    val bridgePin: String = "482915",
    val bridgePort: Int = 39471,
    val oscEnabled: Boolean = false,
    val oscHost: String = "192.168.1.100",
    val oscPort: Int = 9000,
    val oscVrcosc: Boolean = true,
    val oscNyades: Boolean = true,
    val oscClassic: Boolean = false,
    val oscDigits: Boolean = false,
    val oscChatbox: Boolean = false,
    val oscChatboxSmart: Boolean = true,
    val oscChatboxMusic: Boolean = true,
    val oscChatboxTpl: String = "{beat} {bpm} BPM · {zone}",
    val oscChatboxIntervalMs: Int = 2500,
    val touchEnabled: Boolean = false,
    val touchPort: Int = 9001,
    val touchThresholdPct: Int = 65,
    val touchCooldownMs: Long = 2500L,
    val touchZones: List<TouchZoneConfig> = defaultTouchZones(),
    val notifMirrorEnabled: Boolean = false,
    val notifMessengersOnly: Boolean = true,
    val weatherCity: String = "Tokyo",
    val mediaRemoteEnabled: Boolean = true,
    // Google Fit / Android Health Connect integration
    val healthConnectAutoSync: Boolean = true,
    val lastHcSyncMs: Long = 0L,
    val lastHcSyncSummary: String = "",
    // Watch D3 Sensor & Profile Controls
    val watchAutoHr: Boolean = true,
    val watchTruSleep: Boolean = true,
    val watchAutoSpo2: Boolean = true,
    val watchAutoSkinTemp: Boolean = true,
    val watchAutoStress: Boolean = true,
    val watchHighHrAlert: Boolean = false,
    val watchHighHrBpm: Int = 150,
    val watchLowHrAlert: Boolean = false,
    val watchLowHrBpm: Int = 45,
    val watchLowSpo2Alert: Boolean = false,
    val watchLowSpo2Pct: Int = 90,
    val watchStepGoal: Int = 10000,
    val watchHeightCm: Int = 175,
    val watchWeightKg: Int = 70,
    val watchAge: Int = 25,
    val watchMale: Boolean = true,
    val watchImperial: Boolean = false,
    // Watch D3 Pro Controls (Raise-to-Wake, DND, Camera Shutter, Quick Replies)
    val watchRaiseToWake: Boolean = true,
    val watchDndEnabled: Boolean = false,
    val watchDndStartHour: Int = 23,
    val watchDndStartMin: Int = 0,
    val watchDndEndHour: Int = 7,
    val watchDndEndMin: Int = 0,
    val watchCameraRemote: Boolean = false,
    val watchQuickReplies: List<String> = listOf("OK", "On my way!", "I'll call back", "Busy right now"),
)

fun defaultTouchZones(): List<TouchZoneConfig> = listOf(
    TouchZoneConfig(0, "Head", true, "/avatar/parameters/Nyades/Contact/Head", "soft"),
    TouchZoneConfig(1, "Chest", true, "/avatar/parameters/Nyades/Contact/Chest", "heartbeat"),
    TouchZoneConfig(2, "Back", false, "/avatar/parameters/Nyades/Contact/Back", "strong"),
    TouchZoneConfig(3, "Hips", false, "/avatar/parameters/Nyades/Contact/Hips", "soft"),
    TouchZoneConfig(4, "Left hand", true, "/avatar/parameters/Nyades/Contact/LeftHand", "double"),
    TouchZoneConfig(5, "Right hand", true, "/avatar/parameters/Nyades/Contact/RightHand", "double"),
    TouchZoneConfig(6, "Left foot", false, "/avatar/parameters/Nyades/Contact/LeftFoot", "tap"),
    TouchZoneConfig(7, "Right foot", false, "/avatar/parameters/Nyades/Contact/RightFoot", "tap"),
)

class PulseStore(context: Context) {
    private val prefs: SharedPreferences =
        context.getSharedPreferences("nyades_pulse_prefs", Context.MODE_PRIVATE)
    private val rng = SecureRandom()

    fun generatePin(): String = "%06d".format(rng.nextInt(1_000_000))

    fun getOrCreateDeviceId(): String {
        val cur = prefs.getString("device_id", null)
        if (!cur.isNullOrBlank() && cur.length == 32) return cur
        return rotateDeviceId()
    }

    fun rotateDeviceId(): String {
        val fresh = NativeCore.nativeRandomHex(16).lowercase()
        prefs.edit().putString("device_id", fresh).apply()
        return fresh
    }

    fun hasHiChainToken(mac: String): Boolean = getHiChainToken(mac).isNotEmpty()

    fun getHiChainToken(mac: String): ByteArray {
        val hex = prefs.getString("tok_${mac.uppercase()}", "") ?: ""
        return NativeCore.hexToBytes(hex)
    }

    fun saveHiChainToken(mac: String, token: ByteArray) {
        prefs.edit().putString("tok_${mac.uppercase()}", NativeCore.bytesToHex(token)).apply()
    }

    fun clearHiChainToken(mac: String) {
        prefs.edit().remove("tok_${mac.uppercase()}").apply()
    }

    fun load(): PulseConfig {
        val pin = prefs.getString("bridge_pin", null)?.takeIf { it.length == 6 } ?: run {
            val fresh = generatePin()
            prefs.edit().putString("bridge_pin", fresh).apply()
            fresh
        }
        val defaults = defaultTouchZones()
        val zones = defaults.map { z ->
            z.copy(
                enabled = prefs.getBoolean("tz_en_${z.index}", z.enabled),
                address = prefs.getString("tz_addr_${z.index}", z.address) ?: z.address,
                haptic = prefs.getString("tz_hap_${z.index}", z.haptic) ?: z.haptic,
            )
        }
        return PulseConfig(
            language = prefs.getString("lang", "en") ?: "en",
            deviceMode = prefs.getString("device_mode", "huawei") ?: "huawei",
            watchMac = prefs.getString("watch_mac", "") ?: "",
            watchName = prefs.getString("watch_name", "") ?: "",
            bleAddress = prefs.getString("ble_addr", "") ?: "",
            bleName = prefs.getString("ble_name", "") ?: "",
            huaweiId = prefs.getString("huawei_id", "") ?: "",
            deviceId = getOrCreateDeviceId(),
            watchAutoConnect = prefs.getBoolean("watch_auto_connect", false),
            liveHrEnabled = prefs.getBoolean("live_hr", false),
            liveHrActiveRri = prefs.getBoolean("live_hr_rri", false),
            bridgeEnabled = prefs.getBoolean("bridge_enabled", true),
            bridgePin = pin,
            bridgePort = prefs.getInt("bridge_port", 39471).coerceIn(1024, 65535),
            oscEnabled = prefs.getBoolean("osc_enabled", false),
            oscHost = prefs.getString("osc_host", "192.168.1.100") ?: "192.168.1.100",
            oscPort = prefs.getInt("osc_port", 9000).coerceIn(1024, 65535),
            oscVrcosc = prefs.getBoolean("osc_vrcosc", true),
            oscNyades = prefs.getBoolean("osc_nyades", true),
            oscClassic = prefs.getBoolean("osc_classic", false),
            oscDigits = prefs.getBoolean("osc_digits", false),
            oscChatbox = prefs.getBoolean("osc_chatbox", false),
            oscChatboxSmart = prefs.getBoolean("osc_chatbox_smart", true),
            oscChatboxMusic = prefs.getBoolean("osc_chatbox_music", true),
            oscChatboxTpl = prefs.getString("osc_chatbox_tpl", "{beat} {bpm} BPM · {zone}")
                ?: "{beat} {bpm} BPM · {zone}",
            oscChatboxIntervalMs = prefs.getInt("osc_chatbox_ms", 2500).coerceIn(1500, 15000),
            touchEnabled = prefs.getBoolean("touch_enabled", false),
            touchPort = prefs.getInt("touch_port", 9001).coerceIn(1024, 65535),
            touchThresholdPct = prefs.getInt("touch_thr", 65).coerceIn(10, 100),
            touchCooldownMs = prefs.getLong("touch_cd", 2500L).coerceIn(500L, 15000L),
            touchZones = zones,
            notifMirrorEnabled = prefs.getBoolean("notif_mirror", false),
            notifMessengersOnly = prefs.getBoolean("notif_msg_only", true),
            weatherCity = prefs.getString("weather_city", "Tokyo") ?: "Tokyo",
            mediaRemoteEnabled = prefs.getBoolean("media_remote", true),
            healthConnectAutoSync = prefs.getBoolean("hc_auto_sync", true),
            lastHcSyncMs = prefs.getLong("hc_last_sync_ms", 0L),
            lastHcSyncSummary = prefs.getString("hc_last_sync_summary", "") ?: "",
            watchAutoHr = prefs.getBoolean("w_auto_hr", true),
            watchTruSleep = prefs.getBoolean("w_trusleep", true),
            watchAutoSpo2 = prefs.getBoolean("w_auto_spo2", true),
            watchAutoSkinTemp = prefs.getBoolean("w_auto_temp", true),
            watchAutoStress = prefs.getBoolean("w_auto_stress", true),
            watchHighHrAlert = prefs.getBoolean("w_hi_hr_en", false),
            watchHighHrBpm = prefs.getInt("w_hi_hr_bpm", 150).coerceIn(100, 180),
            watchLowHrAlert = prefs.getBoolean("w_lo_hr_en", false),
            watchLowHrBpm = prefs.getInt("w_lo_hr_bpm", 45).coerceIn(40, 70),
            watchLowSpo2Alert = prefs.getBoolean("w_lo_spo2_en", false),
            watchLowSpo2Pct = prefs.getInt("w_lo_spo2_pct", 90).coerceIn(70, 95),
            watchStepGoal = prefs.getInt("w_step_goal", 10000).coerceIn(1000, 50000),
            watchHeightCm = prefs.getInt("w_height", 175).coerceIn(100, 230),
            watchWeightKg = prefs.getInt("w_weight", 70).coerceIn(30, 220),
            watchAge = prefs.getInt("w_age", 25).coerceIn(10, 110),
            watchMale = prefs.getBoolean("w_male", true),
            watchImperial = prefs.getBoolean("w_imperial", false),
            watchRaiseToWake = prefs.getBoolean("w_raise_wake", true),
            watchDndEnabled = prefs.getBoolean("w_dnd_en", false),
            watchDndStartHour = prefs.getInt("w_dnd_sh", 23).coerceIn(0, 23),
            watchDndStartMin = prefs.getInt("w_dnd_sm", 0).coerceIn(0, 59),
            watchDndEndHour = prefs.getInt("w_dnd_eh", 7).coerceIn(0, 23),
            watchDndEndMin = prefs.getInt("w_dnd_em", 0).coerceIn(0, 59),
            watchCameraRemote = prefs.getBoolean("w_cam_remote", false),
            watchQuickReplies = (prefs.getString("w_quick_replies", null)
                ?.split("\u001F")
                ?.map { it.trim() }
                ?.filter { it.isNotEmpty() }
                ?.takeIf { it.isNotEmpty() }
                ?: listOf("OK", "On my way!", "I'll call back", "Busy right now")),
        )
    }

    fun save(cfg: PulseConfig) {
        val ed = prefs.edit()
            .putString("lang", cfg.language)
            .putString("device_mode", cfg.deviceMode)
            .putString("watch_mac", cfg.watchMac)
            .putString("watch_name", cfg.watchName)
            .putString("ble_addr", cfg.bleAddress)
            .putString("ble_name", cfg.bleName)
            .putString("huawei_id", cfg.huaweiId)
            .putBoolean("watch_auto_connect", cfg.watchAutoConnect)
            .putBoolean("live_hr", cfg.liveHrEnabled)
            .putBoolean("live_hr_rri", cfg.liveHrActiveRri)
            .putBoolean("bridge_enabled", cfg.bridgeEnabled)
            .putString("bridge_pin", cfg.bridgePin)
            .putInt("bridge_port", cfg.bridgePort)
            .putBoolean("osc_enabled", cfg.oscEnabled)
            .putString("osc_host", cfg.oscHost)
            .putInt("osc_port", cfg.oscPort)
            .putBoolean("osc_vrcosc", cfg.oscVrcosc)
            .putBoolean("osc_nyades", cfg.oscNyades)
            .putBoolean("osc_classic", cfg.oscClassic)
            .putBoolean("osc_digits", cfg.oscDigits)
            .putBoolean("osc_chatbox", cfg.oscChatbox)
            .putBoolean("osc_chatbox_smart", cfg.oscChatboxSmart)
            .putBoolean("osc_chatbox_music", cfg.oscChatboxMusic)
            .putString("osc_chatbox_tpl", cfg.oscChatboxTpl)
            .putInt("osc_chatbox_ms", cfg.oscChatboxIntervalMs)
            .putBoolean("touch_enabled", cfg.touchEnabled)
            .putInt("touch_port", cfg.touchPort)
            .putInt("touch_thr", cfg.touchThresholdPct)
            .putLong("touch_cd", cfg.touchCooldownMs)
            .putBoolean("notif_mirror", cfg.notifMirrorEnabled)
            .putBoolean("notif_msg_only", cfg.notifMessengersOnly)
            .putString("weather_city", cfg.weatherCity)
            .putBoolean("media_remote", cfg.mediaRemoteEnabled)
            .putBoolean("hc_auto_sync", cfg.healthConnectAutoSync)
            .putLong("hc_last_sync_ms", cfg.lastHcSyncMs)
            .putString("hc_last_sync_summary", cfg.lastHcSyncSummary)
            .putBoolean("w_auto_hr", cfg.watchAutoHr)
            .putBoolean("w_trusleep", cfg.watchTruSleep)
            .putBoolean("w_auto_spo2", cfg.watchAutoSpo2)
            .putBoolean("w_auto_temp", cfg.watchAutoSkinTemp)
            .putBoolean("w_auto_stress", cfg.watchAutoStress)
            .putBoolean("w_hi_hr_en", cfg.watchHighHrAlert)
            .putInt("w_hi_hr_bpm", cfg.watchHighHrBpm)
            .putBoolean("w_lo_hr_en", cfg.watchLowHrAlert)
            .putInt("w_lo_hr_bpm", cfg.watchLowHrBpm)
            .putBoolean("w_lo_spo2_en", cfg.watchLowSpo2Alert)
            .putInt("w_lo_spo2_pct", cfg.watchLowSpo2Pct)
            .putInt("w_step_goal", cfg.watchStepGoal)
            .putInt("w_height", cfg.watchHeightCm)
            .putInt("w_weight", cfg.watchWeightKg)
            .putInt("w_age", cfg.watchAge)
            .putBoolean("w_male", cfg.watchMale)
            .putBoolean("w_imperial", cfg.watchImperial)
            .putBoolean("w_raise_wake", cfg.watchRaiseToWake)
            .putBoolean("w_dnd_en", cfg.watchDndEnabled)
            .putInt("w_dnd_sh", cfg.watchDndStartHour)
            .putInt("w_dnd_sm", cfg.watchDndStartMin)
            .putInt("w_dnd_eh", cfg.watchDndEndHour)
            .putInt("w_dnd_em", cfg.watchDndEndMin)
            .putBoolean("w_cam_remote", cfg.watchCameraRemote)
            .putString("w_quick_replies", cfg.watchQuickReplies.joinToString("\u001F"))
        for (z in cfg.touchZones) {
            ed.putBoolean("tz_en_${z.index}", z.enabled)
                .putString("tz_addr_${z.index}", z.address)
                .putString("tz_hap_${z.index}", z.haptic)
        }
        ed.apply()
    }
}
