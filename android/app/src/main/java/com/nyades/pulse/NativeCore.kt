package com.nyades.pulse

object ByteCodec {
    fun hexToBytes(hex: String): ByteArray {
        val clean = hex.trim()
        if (clean.length % 2 != 0 || clean.isEmpty()) return ByteArray(0)
        val out = ByteArray(clean.length / 2)
        for (i in out.indices) {
            val hi = Character.digit(clean[i * 2], 16)
            val lo = Character.digit(clean[i * 2 + 1], 16)
            if (hi < 0 || lo < 0) return ByteArray(0)
            out[i] = ((hi shl 4) or lo).toByte()
        }
        return out
    }

    fun bytesToHex(bytes: ByteArray): String {
        val chars = "0123456789ABCDEF"
        val sb = StringBuilder(bytes.size * 2)
        for (b in bytes) {
            val v = b.toInt() and 0xFF
            sb.append(chars[v ushr 4])
            sb.append(chars[v and 0x0F])
        }
        return sb.toString()
    }

    fun rrListToBeBytes(rr: List<Int>): ByteArray {
        val out = ByteArray(rr.size * 2)
        for (i in rr.indices) {
            val v = rr[i].coerceIn(0, 65535)
            out[i * 2] = ((v ushr 8) and 0xFF).toByte()
            out[i * 2 + 1] = (v and 0xFF).toByte()
        }
        return out
    }
}

object NativeCore {
    init {
        System.loadLibrary("nyades_pulse_android")
    }

    // Version & utility
    external fun nativeVersion(): String
    external fun nativeSha256(data: ByteArray): ByteArray
    external fun nativeRandomHex(nBytes: Int): String

    // NPB1 Encrypted PC Bridge server
    external fun nativeBridgeAcceptHello(pin: String, clientHello: ByteArray): String
    external fun nativeBridgeVerifyAuth(handle: Long, clientAuth: ByteArray): Int
    external fun nativeBridgeEncryptS2C(handle: Long, msgType: Int, payload: ByteArray): ByteArray
    external fun nativeBridgeDecryptC2S(handle: Long, ciphertext: ByteArray): ByteArray
    external fun nativeBridgeClose(handle: Long)
    external fun nativeBridgeBuildReady(macHex: String, mode: Int, watchName: String): ByteArray
    external fun nativeBridgeBuildBleSample(
        bpm: Int,
        contactLost: Boolean,
        battery: Int,
        rrMsBytes: ByteArray,
    ): ByteArray

    // Huawei LinkLayer v2 & HiChain
    external fun nativeParserCreate(): Long
    external fun nativeParserClose(handle: Long)
    external fun nativeParserFeed(
        handle: Long,
        chunk: ByteArray,
        sessionKey: ByteArray,
        useGcm: Boolean,
    ): String

    external fun nativeBuildFrames(
        sid: Int,
        cid: Int,
        rawBody: ByteArray,
        sessionKey: ByteArray,
        useGcm: Boolean,
        encrypt: Boolean,
        sliced: Boolean,
        sliceSize: Int,
    ): ByteArray

    external fun nativeParseLinkInfo(body: ByteArray): String
    external fun nativeBuildSecurityNeg(devId: String, encryptMethod: Int): ByteArray
    external fun nativeParseAuthRoute(body: ByteArray): Int
    external fun nativeDerivePinKey(authVersion: Int, encryptMethod: Int, pinBody: ByteArray): ByteArray
    external fun nativeHiChainStart(op: Int, key: ByteArray, devId: String, reqId: Long): String
    external fun nativeHiChainStep(handle: Long, replyBody: ByteArray): String

    // Watch D3 protocol builders & telemetry parsers
    external fun nativeBuildD3PostAuth(
        step: Int,
        argStr: String,
        argBytes: ByteArray,
        nowSecs: Long,
        tzSecs: Int,
    ): ByteArray

    external fun nativeParseProductInfo(body: ByteArray): String
    external fun nativeCheckBinding(body: ByteArray): Int
    external fun nativeBuildNotification(
        id: Int,
        pkg: String,
        appName: String,
        title: String,
        text: String,
        silent: Boolean,
        unixSecs: Long,
        unixMs: Long,
    ): ByteArray

    external fun nativeBuildCallState(
        id: Int,
        msgType: Int,
        title: String,
        unixSecs: Long,
        unixMs: Long,
    ): ByteArray

    external fun nativeBuildAppSwitches(extraPkg: String): ByteArray
    external fun nativeBuildFindWatch(start: Boolean): ByteArray
    external fun nativeBuildWeather(
        isForecast: Boolean,
        city: String,
        tempC: Int,
        lowC: Int,
        highC: Int,
        humidity: Int,
        windKmh: Int,
        wmoCode: Int,
        nowSecs: Long,
    ): ByteArray

    external fun nativeBuildMusicInfo(artist: String, title: String, playing: Boolean): ByteArray
    external fun nativeParseTelemetry(sid: Int, cid: Int, body: ByteArray): String
    external fun nativeBuildAlarmsTlv(alarmsJson: String): ByteArray
    external fun nativeMergeFaceNames(facesJson: String, namesBody: ByteArray): String
    external fun nativeEncodePhotoBinRgba(
        width: Int,
        height: Int,
        rgba: ByteArray,
        option: Int,
    ): ByteArray

    external fun nativeBuildGallerySave(argsJson: String): ByteArray

    // BLE 0x2A37, HR/HRV/HeartSpike, Gestures, VRChat OSC & Touch Receiver
    external fun nativeParseBleHr(data: ByteArray): String
    external fun nativeHrIngest(bpm: Int, rrBeBytes: ByteArray, smoothPct: Int): String
    external fun nativeHrSnapshot(): String
    external fun nativeHrReset()
    external fun nativeGestureIngest(
        ax: Short,
        ay: Short,
        az: Short,
        gx: Short,
        gy: Short,
        gz: Short,
        gyroRes: Double,
        utcMs: Long,
        sensitivityPct: Int,
    ): Int

    external fun nativeOscTick(inputJson: String): String
    external fun nativeOscSendBool(host: String, port: Int, addr: String, value: Boolean): Boolean
    external fun nativeTouchPoll(configJson: String): String
    external fun nativeTouchStop()

    // Watch D3 Health Suite (24h archive, 0x2C TruSleep & Stress, Workouts, DictSync, Watch Sensors)
    external fun nativeBuildArchiveCountReq(startSecs: Long, endSecs: Long): ByteArray
    external fun nativeBuildArchiveFrameReq(idx: Int): ByteArray
    external fun nativeParseArchiveCount(body: ByteArray): Int
    external fun nativeParseArchiveSamples(body: ByteArray): String
    external fun nativeBuildFileInitReq(
        filename: String,
        fileType: Int,
        startSecs: Long,
        endSecs: Long,
        dictId: Int,
    ): ByteArray
    external fun nativeParseFileInitReply(body: ByteArray): String
    external fun nativeBuildFileParamsReq(fileId: Int): ByteArray
    external fun nativeParseFileParamsReply(body: ByteArray): String
    external fun nativeBuildFileChunkReq(
        fileId: Int,
        offset: Int,
        length: Int,
        fileType: Int,
        dictId: Int,
    ): ByteArray
    external fun nativeParseFileChunkMeta(rawBody: ByteArray): String
    external fun nativeBuildFileDoneReq(fileId: Int): ByteArray
    external fun nativeParseTruSleepSequence(fileBytes: ByteArray): String
    external fun nativeParseStressBin(fileBytes: ByteArray): String
    external fun nativeBuildWorkoutCountReq(startSecs: Long, endSecs: Long): ByteArray
    external fun nativeParseWorkoutIndices(body: ByteArray): String
    external fun nativeBuildWorkoutDetailReq(idx: Int): ByteArray
    external fun nativeParseWorkoutDetail(idx: Int, body: ByteArray): String
    external fun nativeBuildP2pPing(seq: Int): ByteArray
    external fun nativeBuildDictSyncQuery(seq: Int, dictClass: Int, startMs: Long, endMs: Long): ByteArray
    external fun nativeBuildP2pAck(seq: Int, src: String, dst: String, code: Int): ByteArray
    external fun nativeBuildSensorToggle(enabled: Boolean): ByteArray
    external fun nativeBuildThresholdAlert(enabled: Boolean, threshold: Int): ByteArray
    external fun nativeBuildStepGoal(goal: Int): ByteArray
    external fun nativeBuildUserProfile(heightCm: Int, weightKg: Int, age: Int, male: Boolean): ByteArray
    external fun nativeBuildWatchLanguage(locale: String, imperial: Boolean): ByteArray

    // Watch D3 Pro Suite (ECG, GPS/GPX, Music, Apps, .hwt, DND, Raise-to-Wake, Camera, Quick Replies)
    external fun nativeParseEcgBin(fileBytes: ByteArray): String
    external fun nativeParseWorkoutIndicesEx(body: ByteArray): String
    external fun nativeParseGpsBin(fileBytes: ByteArray): String
    external fun nativeBuildGpxXml(title: String, pointsJson: String): String
    external fun nativeBuildMusicInfoReq(): ByteArray
    external fun nativeParseMusicInfoReply(body: ByteArray): String
    external fun nativeBuildMusicListReq(frame: Int, endFrame: Int): ByteArray
    external fun nativeParseMusicPage(body: ByteArray): String
    external fun nativeBuildMusicDeleteReq(songId: Int): ByteArray
    external fun nativeBuildMusicMetaReply(idx: Int, title: String, artist: String): ByteArray
    external fun nativeParseAppParams(body: ByteArray): String
    external fun nativeParseApps(body: ByteArray): String
    external fun nativeBuildAppUninstallReq(pkg: String): ByteArray
    external fun nativeBumpFaceVersion(ver: String): String
    external fun nativeBuildRaiseToWake(enabled: Boolean): ByteArray
    external fun nativeBuildDndSet(
        enabled: Boolean,
        startHour: Int,
        startMin: Int,
        endHour: Int,
        endMin: Int,
        cycleMask: Int,
    ): ByteArray
    external fun nativeBuildDndDelete(): ByteArray
    external fun nativeBuildCameraSetup(state: Int): ByteArray
    external fun nativeParseCameraEvent(body: ByteArray): Int
    external fun nativeBuildQuickRepliesQuery(seq: Int): ByteArray
    external fun nativeBuildQuickRepliesUpdate(seq: Int, repliesJson: String): ByteArray

    fun hexToBytes(hex: String): ByteArray = ByteCodec.hexToBytes(hex)
    fun bytesToHex(bytes: ByteArray): String = ByteCodec.bytesToHex(bytes)
    fun rrListToBeBytes(rr: List<Int>): ByteArray = ByteCodec.rrListToBeBytes(rr)
}
