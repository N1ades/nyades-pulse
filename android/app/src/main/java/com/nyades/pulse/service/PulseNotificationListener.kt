package com.nyades.pulse.service

import android.app.Notification
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification

class PulseNotificationListener : NotificationListenerService() {
    companion object {
        private val MESSENGER_PKGS = setOf(
            "org.telegram.messenger",
            "org.telegram.messenger.web",
            "com.discord",
            "com.whatsapp",
            "com.vkontakte.android",
            "com.instagram.android",
            "com.google.android.apps.messaging",
            "com.android.mms",
            "com.facebook.orca",
            "org.thoughtcrime.securesms",
            "com.Slack",
            "com.microsoft.teams",
            "com.google.android.gm",
            "jp.naver.line.android",
            "com.viber.voip",
        )
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        sbn ?: return
        val pkg = sbn.packageName ?: return
        if (pkg == packageName) return
        val notif = sbn.notification ?: return
        val extras = notif.extras ?: return
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.trim().orEmpty()
        val text = extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()?.trim().orEmpty()
        if (title.isEmpty() && text.isEmpty()) return

        // Detect active media notification for Watch music info + VRChat Chatbox {track}
        if (notif.category == Notification.CATEGORY_TRANSPORT || extras.containsKey(Notification.EXTRA_MEDIA_SESSION)) {
            PulseController.onMediaTrackChanged(artist = text, title = title, playing = true)
            return
        }
        if (sbn.isOngoing) return

        val appName = runCatching {
            val ai = packageManager.getApplicationInfo(pkg, 0)
            packageManager.getApplicationLabel(ai).toString()
        }.getOrDefault(pkg.substringAfterLast('.'))

        val isMessenger = pkg in MESSENGER_PKGS ||
            notif.category == Notification.CATEGORY_MESSAGE ||
            notif.category == Notification.CATEGORY_EMAIL
        PulseController.onAndroidNotificationPosted(pkg, appName, title, text, isMessenger)
    }
}
