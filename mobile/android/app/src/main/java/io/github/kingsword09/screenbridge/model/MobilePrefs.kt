package io.github.kingsword09.screenbridge.model

import android.content.Context
import android.content.SharedPreferences

/**
 * Android-specific touch & mobile UX preferences stored in SharedPreferences.
 */
data class MobileControlPrefs(
    val touchMode: TouchMode = TouchMode.Trackpad,
    val sensitivity: Float = 1.0f,
    val naturalScroll: Boolean = true,
    val hapticFeedback: Boolean = true,
    val keepScreenOn: Boolean = true,
    /** Landscape: the quick rail is folded into a small handle on the right edge. */
    val quickRailCollapsed: Boolean = false,
    val macGestures: Boolean = false,
    val macThreeFingerDrag: Boolean = false,
    val macSwipePages: Boolean = false,
)

class MobilePrefsStore(context: Context) {
    private val appContext = context.applicationContext
    private val prefs: SharedPreferences =
        appContext.getSharedPreferences("screenbridge_mobile_prefs", Context.MODE_PRIVATE)

    init {
        migrateLegacyPreferences()
    }

    private fun migrateLegacyPreferences() {
        val legacy = appContext.getSharedPreferences("uulan_mobile_prefs", Context.MODE_PRIVATE)
        val oldValues = legacy.all
        if (prefs.all.isNotEmpty() || oldValues.isEmpty()) return

        val editor = prefs.edit()
        oldValues.forEach { (key, value) ->
            when (value) {
                is String -> editor.putString(key, value)
                is Boolean -> editor.putBoolean(key, value)
                is Float -> editor.putFloat(key, value)
                is Int -> editor.putInt(key, value)
                is Long -> editor.putLong(key, value)
                is Set<*> -> editor.putStringSet(key, value.filterIsInstance<String>().toSet())
            }
        }
        if (editor.commit()) legacy.edit().clear().apply()
    }

    fun load(): MobileControlPrefs = MobileControlPrefs(
        touchMode = TouchMode.fromId(prefs.getString(KEY_TOUCH_MODE, null)),
        sensitivity = prefs.getFloat(KEY_SENSITIVITY, 1.0f).coerceIn(0.25f, 3.0f),
        naturalScroll = prefs.getBoolean(KEY_NATURAL_SCROLL, true),
        hapticFeedback = prefs.getBoolean(KEY_HAPTIC, true),
        keepScreenOn = prefs.getBoolean(KEY_KEEP_SCREEN_ON, true),
        quickRailCollapsed = prefs.getBoolean(KEY_QUICK_RAIL_COLLAPSED, false),
        macGestures = prefs.getBoolean(KEY_MAC_GESTURES, false),
        macThreeFingerDrag = prefs.getBoolean(KEY_MAC_DRAG, false),
        macSwipePages = prefs.getBoolean(KEY_MAC_PAGES, false),
    )

    fun save(value: MobileControlPrefs) {
        prefs.edit()
            .putString(KEY_TOUCH_MODE, value.touchMode.id)
            .putFloat(KEY_SENSITIVITY, value.sensitivity.coerceIn(0.25f, 3.0f))
            .putBoolean(KEY_NATURAL_SCROLL, value.naturalScroll)
            .putBoolean(KEY_HAPTIC, value.hapticFeedback)
            .putBoolean(KEY_KEEP_SCREEN_ON, value.keepScreenOn)
            .putBoolean(KEY_QUICK_RAIL_COLLAPSED, value.quickRailCollapsed)
            .putBoolean(KEY_MAC_GESTURES, value.macGestures)
            .putBoolean(KEY_MAC_DRAG, value.macThreeFingerDrag)
            .putBoolean(KEY_MAC_PAGES, value.macSwipePages)
            .apply()
    }

    companion object {
        private const val KEY_MAC_GESTURES = "mac_gestures"
        private const val KEY_MAC_DRAG = "mac_three_finger_drag"
        private const val KEY_MAC_PAGES = "mac_swipe_pages"
        private const val KEY_TOUCH_MODE = "touch_mode"
        private const val KEY_SENSITIVITY = "sensitivity"
        private const val KEY_NATURAL_SCROLL = "natural_scroll"
        private const val KEY_HAPTIC = "haptic"
        private const val KEY_KEEP_SCREEN_ON = "keep_screen_on"
        private const val KEY_QUICK_RAIL_COLLAPSED = "quick_rail_collapsed"
    }
}
