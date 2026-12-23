package com.nyades.pulse.ui

class Strings(val ru: Boolean) {
    val tabPulse get() = if (ru) "Здоровье" else "Health"
    val tabBridge get() = if (ru) "Мост ПК" else "Bridge"
    val tabVrchat get() = "VRChat"
    val tabStudio get() = if (ru) "Студия" else "Studio"
    val tabWatch get() = if (ru) "Часы" else "Watch"

    // Health Hub sections
    val secOverview get() = if (ru) "Обзор" else "Overview"
    val secHeart get() = if (ru) "Пульс" else "Heart"
    val secSleep get() = if (ru) "Сон" else "Sleep"
    val secBp get() = if (ru) "Давление" else "BP"
    val secVitals get() = if (ru) "Стресс" else "Stress"
    val secFit get() = "Google Fit"

    val readinessTitle get() = if (ru) "Готовность организма" else "Daily Readiness"
    val syncWatchNow get() = if (ru) "Синхр. часы" else "Sync Watch"
    val syncing get() = if (ru) "Синхронизация…" else "Syncing…"
    val liveHr get() = if (ru) "Live-стрим пульса (каждые 5с)" else "Live HR Stream (every 5s)"
    val liveHrSub get() = if (ru) {
        "Постоянный поток BPM в приложение/VRChat. Держит зелёный LED постоянно включённым."
    } else {
        "Real-time BPM stream to phone/VRChat. Keeps the green optical LED constantly active."
    }
    val activeRri get() = if (ru) "Точный HRV (RR-интервалы)" else "Beat-by-Beat HRV (RR)"
    val activeRriSub get() = if (ru) {
        "Поударный оптический режим (работает только при включённом Live-стриме, выше расход)."
    } else {
        "High-rate beat interval stream (requires Live HR Stream; higher LED & battery use)."
    }
    val exportCsv get() = if (ru) "Экспорт CSV" else "Export CSV"
    val resetSession get() = if (ru) "Сброс" else "Reset"

    // Heart
    val heartTitle get() = if (ru) "Пульс и HRV" else "Heart Rate & HRV"
    val heart24h get() = if (ru) "Архив пульса за 24ч" else "24h Watch HR Archive"
    val restingHr get() = if (ru) "В покое" else "Resting"

    // Sleep
    val sleepTitle get() = if (ru) "Сон · TruSleep™" else "Sleep · TruSleep™"
    val sleepScoreShort get() = if (ru) "Оценка" else "Score"
    val sleepEfficiency get() = if (ru) "Эффективность" else "Efficiency"
    val stageDeep get() = if (ru) "Глубокий" else "Deep"
    val stageLight get() = if (ru) "Лёгкий" else "Light"
    val stageRem get() = "REM"
    val stageAwake get() = if (ru) "Бодрств." else "Awake"
    val stageNap get() = if (ru) "Дневной" else "Nap"
    val breathRate get() = if (ru) "Дыхание" else "Breath"
    val noSleepYet get() = if (ru) {
        "Подключите Watch D3 и нажмите «Синхр. часы», чтобы загрузить фазы сна TruSleep."
    } else {
        "Connect Watch D3 and tap Sync Watch to pull TruSleep nights & stages."
    }

    // Blood Pressure
    val bpTitle get() = if (ru) "Давление" else "Blood Pressure"
    val bpLogBtn get() = if (ru) "+ Записать" else "+ Log Reading"
    val bpDialogTitle get() = if (ru) "Новое измерение давления" else "Log Blood Pressure"
    val bpSys get() = if (ru) "Систолическое (верхнее)" else "Systolic (mmHg)"
    val bpDia get() = if (ru) "Диастолическое (нижнее)" else "Diastolic (mmHg)"
    val bpPulse get() = if (ru) "Пульс (уд/мин)" else "Pulse (BPM)"
    val bpNote get() = if (ru) "Заметка (необяз.)" else "Note (optional)"
    val bpSave get() = if (ru) "Сохранить" else "Save"
    val bpEmpty get() = if (ru) {
        "Измерьте давление манжетой Watch D3 или добавьте замер вручную — данные сразу синхронизируются с Google Fit."
    } else {
        "Measure with Watch D3 cuff or log a reading — synced straight to Google Fit via Health Connect."
    }

    fun bpCategory(sys: Int, dia: Int): Pair<String, Long> = when {
        sys >= 180 || dia >= 120 -> (if (ru) "Криз" else "Crisis") to 0xFFEF4444
        sys >= 140 || dia >= 90 -> (if (ru) "Высокое II" else "High Stage 2") to 0xFFFB7185
        sys >= 130 || dia >= 80 -> (if (ru) "Высокое I" else "High Stage 1") to 0xFFF97316
        sys >= 120 && dia < 80 -> (if (ru) "Повышенное" else "Elevated") to 0xFFFBBF24
        sys < 90 || dia < 60 -> (if (ru) "Пониженное" else "Low") to 0xFF38BDF8
        else -> (if (ru) "Норма" else "Optimal") to 0xFF34D399
    }

    // Stress, SpO2, Activity
    val stressTitle get() = if (ru) "Стресс (48ч)" else "Stress (48h)"
    fun stressLevelLabel(level: Int): String = when (level) {
        1 -> if (ru) "Спокойствие" else "Relaxed"
        2 -> if (ru) "Норма" else "Normal"
        3 -> if (ru) "Умеренный" else "Moderate"
        else -> if (ru) "Высокий" else "High"
    }
    val spo2TempTitle get() = if (ru) "SpO2 и Температура" else "SpO2 & Skin Temp"
    val activityTitle get() = if (ru) "Активность и Тренировки" else "Activity & Workouts"

    // Google Fit / Health Connect
    val fitTitle get() = if (ru) "Google Fit и Health Connect" else "Google Fit & Health Connect"
    val fitConnect get() = if (ru) "Подключить Google Fit" else "Connect Google Fit"
    val fitSyncNow get() = if (ru) "Синхр. в Google Fit" else "Sync to Google Fit"
    val fitOpen get() = if (ru) "Открыть Google Fit" else "Open Google Fit"
    val fitAutoSync get() = if (ru) "Авто-синхронизация после часов" else "Auto-sync after Watch sync"
    val fitSettings get() = if (ru) "Настройки Health Connect" else "Health Connect Settings"

    // Bridge / Pairing
    val pcBridgeTitle get() = if (ru) "Мост к ПК (Windows)" else "PC Bridge (Windows)"
    val pcBridgeDesc get() = if (ru) {
        "Позволяет ПК-версии Nyades Pulse подключиться к часам через этот телефон по Wi-Fi или USB (AES-256-GCM)."
    } else {
        "Lets desktop Windows Nyades Pulse connect to your watch through this phone over Wi-Fi or USB (AES-256-GCM)."
    }
    val pinLabel get() = if (ru) "6-значный PIN моста" else "6-Digit Bridge PIN"
    val newPin get() = if (ru) "Новый PIN" else "New PIN"
    val watchSource get() = if (ru) "Подключение часов" else "Watch Connection"
    val refresh get() = if (ru) "Обновить" else "Refresh"
    val connect get() = if (ru) "Подключить часы" else "Connect Watch"
    val pairAndConnect get() = if (ru) "Сопрячь и подключить" else "Pair & Connect"
    val repairWatch get() = if (ru) "Перепривязать" else "Re-pair"
    val cancel get() = if (ru) "Отмена" else "Cancel"
    val disconnect get() = if (ru) "Отключить" else "Disconnect"
    val useOnPhone get() = if (ru) "Переключить на телефон" else "Use Watch on Phone"
    val resumePcBridge get() = if (ru) "Вернуть мост ПК" else "Resume PC Bridge"
    val pcOwnsWatchBanner get() = if (ru) {
        "Часы подключены к ПК через этот телефон (PC ON). Нажмите кнопку ниже, если хотите управлять ими прямо с телефона."
    } else {
        "Watch D3 is actively connected to your Windows PC via Phone Bridge (PC ON). Tap below to switch control to this phone."
    }
    val batteryKeepAliveTitle get() = if (ru) "Работа в фоне 24/7 (без сна)" else "Keep Alive 24/7 (Battery)"
    val batteryKeepAliveBtn get() = if (ru) "Разрешить" else "Allow"
    val openBtSettings get() = if (ru) "Настройки Bluetooth" else "Bluetooth Settings"
    val scanBle get() = if (ru) "Поиск BLE 0x180D" else "Scan BLE 0x180D"
    val huaweiIdLabel get() = if (ru) "Huawei ID (цифры аккаунта)" else "Huawei ID (numeric account ID)"
    val huaweiIdHint get() = if (ru) {
        "Нужен для привязки Watch D3 (Huawei Health → Я → Профиль или скопируйте с ПК)."
    } else {
        "Required by Watch D3 (Huawei Health → Me → Profile, or copy from Windows Pulse)."
    }

    // VRChat
    val vrchatOsc get() = if (ru) "Отправка VRChat OSC" else "VRChat OSC Output"
    val vrchatHost get() = if (ru) "IP адрес ПК / Quest с VRChat" else "VRChat PC / Quest IP"
    val touchAlerts get() = if (ru) "Вибрация от касаний (8 зон)" else "VRChat Touch Alerts (8 Zones)"
    val chatboxTitle get() = if (ru) "Реактивный Chatbox 2.0" else "Reactive Chatbox 2.0"

    // Studio
    val studioTitle get() = if (ru) "Студия циферблатов Watch D3" else "Watch D3 Screen Studio"
    val pickPhoto get() = if (ru) "Выбрать фото" else "Pick Photo"
    val clearPhoto get() = if (ru) "Убрать фото" else "Clear Photo"
    val pushToWatch get() = if (ru) "Загрузить на часы" else "Push to Watch D3"
    val installedFaces get() = if (ru) "Циферблаты на часах" else "Installed Watch Faces"

    // Watch Tab & Sensors
    val quickActions get() = if (ru) "Управление часами" else "Watch Controls"
    val findWatch get() = if (ru) "Найти часы" else "Find Watch"
    val stopRing get() = if (ru) "Стоп" else "Stop Ring"
    val syncTime get() = if (ru) "Синхр. время" else "Sync Time"
    val syncHealth get() = if (ru) "Полная синхр." else "Full Sync"
    val sensorsTitle get() = if (ru) "Фоновые датчики Watch D3 (LED)" else "Watch D3 Background Sensors"
    val sensorsHint get() = if (ru) {
        "Каждый переключатель меняет только свой датчик на часах сразу, не трогая остальные."
    } else {
        "Each switch updates only its own Watch D3 sensor immediately — nothing else is overwritten."
    }
    val sensorAutoHr get() = if (ru) "Фоновый пульс 24/7" else "24/7 Continuous HR"
    val sensorAutoHrSub get() = if (ru) {
        "Автозамер пульса на часах в фоне (периодически мигает зелёный LED)."
    } else {
        "Watch-side background HR sampling (blinks green LED periodically on wrist)."
    }
    val sensorTruSleep get() = if (ru) "Мониторинг сна TruSleep™" else "Huawei TruSleep™"
    val sensorTruSleepSub get() = if (ru) {
        "Фазы сна Deep/Light/REM ночью (ИК-датчик во время сна)."
    } else {
        "Nighttime Deep/Light/REM stages using infrared sleep sensing."
    }
    val sensorAutoSpo2 get() = if (ru) "Авто-измерение SpO2" else "Auto SpO2 Monitoring"
    val sensorAutoSpo2Sub get() = if (ru) {
        "Фоновый замер кислорода крови в покое (красный/ИК LED)."
    } else {
        "Background blood oxygen checks while resting (red/IR LED)."
    }
    val sensorAutoStress get() = if (ru) "Фоновый мониторинг стресса" else "Auto Stress Tracking"
    val sensorAutoStressSub get() = if (ru) {
        "Периодический расчёт стресса часами по оптическому пульсометру."
    } else {
        "Periodic background stress calculation via optical PPG sensor."
    }
    val sensorSkinTemp get() = if (ru) "Температура кожи" else "Continuous Skin Temp"
    val sensorSkinTempSub get() = if (ru) {
        "Контактный термодатчик кожи (без оптического LED)."
    } else {
        "Contact skin thermistor (no optical LED)."
    }
    val alertsCardTitle get() = if (ru) "Тревоги и цель шагов" else "Health Alerts & Step Goal"
    val sensorHighHr get() = if (ru) "Тревога высокого пульса" else "High HR Alert"
    val sensorLowHr get() = if (ru) "Тревога низкого пульса" else "Low HR Alert"
    val sensorLowSpo2 get() = if (ru) "Тревога низкого SpO2" else "Low SpO2 Alert"
    val stepGoalLabel get() = if (ru) "Цель шагов в день" else "Daily Step Goal"
    val saveThreshold get() = if (ru) "Сохранить" else "Save"
    val profileTitle get() = if (ru) "Профиль тела и единицы" else "Body Profile & Units"
    val applyProfile get() = if (ru) "Синхр. профиль" else "Sync Profile"
    val applyWatchLang get() = if (ru) "Язык и единицы на часы" else "Sync Watch Locale"

    val phoneNotifs get() = if (ru) "Уведомления с телефона на часы" else "Mirror Phone Notifications"
    val messengersOnly get() = if (ru) "Только мессенджеры и почта" else "Messengers & email only"
    val grantNotifAccess get() = if (ru) "Разрешить доступ к уведомлениям" else "Open Notification Access"
    val testNotif get() = if (ru) "Тест на часы" else "Send Test"
    val weatherTitle get() = if (ru) "Живая погода (Open-Meteo)" else "Live Weather (Open-Meteo)"
    val pushWeather get() = if (ru) "Отправить погоду" else "Fetch & Push"
    val alarmsTitle get() = if (ru) "Будильники часов (до 5)" else "Watch Alarms (up to 5)"
    val addAlarm get() = if (ru) "+ Добавить" else "+ Add Alarm"
    val languageLabel get() = if (ru) "Язык приложения" else "App Language"

    // Watch D3 Pro Suite (ECG, ABPM, Extended Vitals, GPS/GPX, Music, Apps, .hwt, Everyday Controls)
    val ecgTitle get() = if (ru) "ЭКГ · Watch D3" else "ECG · Watch D3"
    val ecgEmpty get() = if (ru) {
        "Сделайте запись ЭКГ на часах Watch D3 и нажмите «Синхр. часы» — здесь появится осциллограмма, ритм и экспорт отчёта PNG."
    } else {
        "Record an ECG on Watch D3 and tap Sync Watch to view the waveform grid, rhythm summary, and export a PNG report."
    }
    val ecgSharePng get() = if (ru) "Экспорт PNG" else "Share PNG"
    val abpmDay get() = if (ru) "День (07–22)" else "Day (07–22)"
    val abpmNight get() = if (ru) "Ночь (22–07)" else "Night (22–07)"
    val abpmDipping get() = if (ru) "Ночное снижение" else "Night Dipping"
    val hrvDayLabel get() = if (ru) "HRV (день)" else "Day HRV"
    val emotionLabel get() = if (ru) "Эмоции" else "Emotion"
    val apneaLabel get() = if (ru) "Апноэ сна" else "Sleep Apnea"
    val gpxExport get() = if (ru) "Экспорт GPX" else "Share GPX"
    val hwtTitle get() = if (ru) "Установка циферблатов (.hwt)" else "Install Custom Face (.hwt)"
    val hwtHint get() = if (ru) {
        "Извлекает com.huawei.watchface из .hwt. На HarmonyOS 7 лучше заменить 1 скачанный слот из магазина Huawei."
    } else {
        "Extracts com.huawei.watchface from .hwt. On HarmonyOS 7, replacing a downloaded Store face slot works most reliably."
    }
    val hwtReplaceSlot get() = if (ru) "Заменить слот магазина (реком.)" else "Replace Store slot (recommended)"
    val hwtPickBtn get() = if (ru) "Выбрать .hwt и установить" else "Pick .hwt & Install"
    val everydayTitle get() = if (ru) "Режимы, Жесты и Камера" else "Everyday Watch Controls"
    val raiseToWake get() = if (ru) "Поднятие запястья для активации" else "Raise Wrist to Wake"
    val dndTitle get() = if (ru) "Не беспокоить (расписание)" else "Do Not Disturb (Schedule)"
    val dndApply get() = if (ru) "Применить DND" else "Apply DND"
    val cameraRemote get() = if (ru) "Пульт камеры с часов" else "Remote Camera Shutter"
    val cameraRemoteSub get() = if (ru) {
        "Кнопка затвора на Watch D3 запускает камеру и делает снимок на телефоне."
    } else {
        "Watch D3 shutter button opens phone camera and triggers photo capture."
    }
    val watchMusicTitle get() = if (ru) "Музыка в памяти часов" else "Watch Onboard Music"
    val uploadMp3 get() = if (ru) "+ Загрузить MP3" else "+ Upload MP3"
    val watchAppsTitle get() = if (ru) "Приложения Watch D3 (.hap)" else "Watch Apps (.hap)"
    val installHap get() = if (ru) "+ Установить .hap" else "+ Install .hap"
    val quickRepliesTitle get() = if (ru) "Быстрые ответы на часах" else "Watch Quick Replies"
    val quickRepliesHint get() = if (ru) "По одному ответу на строку (до 10)" else "One short reply per line (up to 10)"
    val saveQuickReplies get() = if (ru) "Отправить на часы" else "Push to Watch"
}
