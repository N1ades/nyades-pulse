package com.nyades.pulse.ui

class Strings(private val ru: Boolean) {
    val tabPulse get() = if (ru) "Пульс" else "Pulse"
    val tabBridge get() = if (ru) "Мост ПК" else "Bridge"
    val tabVrchat get() = "VRChat"
    val tabStudio get() = if (ru) "Студия" else "Studio"
    val tabWatch get() = if (ru) "Часы" else "Watch"

    val liveHr get() = if (ru) "Пульс в реальном времени" else "Live HR from watch"
    val activeRri get() = if (ru) "Точный HRV (RR-интервалы)" else "Active HRV (RR intervals)"
    val exportCsv get() = if (ru) "Экспорт CSV" else "Export CSV"
    val resetSession get() = if (ru) "Сброс" else "Reset"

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
    val openBtSettings get() = if (ru) "Настройки Bluetooth" else "Bluetooth Settings"
    val scanBle get() = if (ru) "Поиск BLE 0x180D" else "Scan BLE 0x180D"
    val huaweiIdLabel get() = if (ru) "Huawei ID (цифры аккаунта)" else "Huawei ID (numeric account ID)"
    val huaweiIdHint get() = if (ru) {
        "Нужен для привязки Watch D3 (Huawei Health → Я → Профиль или скопируйте с ПК)."
    } else {
        "Required by Watch D3 (Huawei Health → Me → Profile, or copy from Windows Pulse)."
    }

    val vrchatOsc get() = if (ru) "Отправка VRChat OSC" else "VRChat OSC Output"
    val vrchatHost get() = if (ru) "IP адрес ПК / Quest с VRChat" else "VRChat PC / Quest IP"
    val touchAlerts get() = if (ru) "Вибрация от касаний (8 зон)" else "VRChat Touch Alerts (8 Zones)"
    val chatboxTitle get() = if (ru) "Реактивный Chatbox 2.0" else "Reactive Chatbox 2.0"

    val studioTitle get() = if (ru) "Студия циферблатов Watch D3" else "Watch D3 Screen Studio"
    val pickPhoto get() = if (ru) "Выбрать фото" else "Pick Photo"
    val clearPhoto get() = if (ru) "Убрать фото" else "Clear Photo"
    val pushToWatch get() = if (ru) "Загрузить на часы" else "Push to Watch D3"
    val installedFaces get() = if (ru) "Циферблаты на часах" else "Installed Watch Faces"

    val quickActions get() = if (ru) "Управление часами" else "Watch Controls"
    val findWatch get() = if (ru) "Найти часы" else "Find Watch"
    val stopRing get() = if (ru) "Стоп" else "Stop Ring"
    val syncTime get() = if (ru) "Синхр. время" else "Sync Time"
    val syncHealth get() = if (ru) "Синхр. здоровье" else "Sync Health"
    val phoneNotifs get() = if (ru) "Уведомления с телефона на часы" else "Mirror Phone Notifications"
    val messengersOnly get() = if (ru) "Только мессенджеры и почта" else "Messengers & email only"
    val grantNotifAccess get() = if (ru) "Разрешить доступ к уведомлениям" else "Open Notification Access"
    val testNotif get() = if (ru) "Тест на часы" else "Send Test"
    val weatherTitle get() = if (ru) "Живая погода (Open-Meteo)" else "Live Weather (Open-Meteo)"
    val pushWeather get() = if (ru) "Отправить погоду" else "Fetch & Push"
    val alarmsTitle get() = if (ru) "Будильники часов (до 5)" else "Watch Alarms (up to 5)"
    val languageLabel get() = if (ru) "Язык приложения" else "App Language"
}
