package io.github.kingsword09.screenbridge.input

import android.os.Build
import android.view.MotionEvent
import android.view.View
import io.github.kingsword09.screenbridge.core.ScreenBridgeNative
import io.github.kingsword09.screenbridge.core.SessionEngine

/** Owns a whole touch sequence once a second finger arrives. Never pass the
 * remaining fingers back to the single-finger or local zoom recognizer. */
internal class MacTrackpadTouch(
    private val view: View,
    private val engine: SessionEngine,
    private val pointer: TouchGestureStateMachine,
    private val sink: TouchGestureStateMachine.InputSink,
    private val density: Float,
) {
    // TP1 mobile ABI in screenbridge_mobile.h
    private companion object {
        const val BEGIN = 0
        const val MOVE = 1
        const val END = 2
        const val CANCEL = 3
        const val FLUSH = 4
        const val WAIT = 1
        const val HAPTIC = 2
        const val DRAG = 3
        const val RIGHT_CLICK = 4
        val EMPTY = FloatArray(0)
    }

    var options: Int? = null
        set(value) {
            if (field != value) cancel()
            field = value
        }

    private var claimed = false
    private var active = false
    private var dragging = false
    private var lastX = 0f
    private var lastY = 0f
    private var lastTime = 0L
    private val flush = Runnable {
        if (send(FLUSH) == RIGHT_CLICK) {
            button(ScreenBridgeNative.BUTTON_RIGHT, true)
            button(ScreenBridgeNative.BUTTON_RIGHT, false)
            sink.onHaptic()
        }
    }

    private fun button(which: Int, down: Boolean) =
        sink.mouseButton(which, down, pointer.pointerX, pointer.pointerY, false)

    private fun send(action: Int, xy: FloatArray = EMPTY): Int {
        val flags = options ?: return 0
        return engine.trackpad(action, xy, view.width / density, flags)
    }

    fun cancel() {
        view.removeCallbacks(flush)
        send(CANCEL)
        active = false
        setDragging(false)
    }

    private fun setDragging(down: Boolean) {
        if (dragging == down) return
        dragging = down
        button(ScreenBridgeNative.BUTTON_LEFT, down)
        if (down) sink.onHaptic()
    }

    fun handle(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            if (active) cancel()
            claimed = false
        }
        if (event.actionMasked == MotionEvent.ACTION_CANCEL) {
            cancel()
            return claimed
        }
        if (!claimed && options != null && event.actionMasked == MotionEvent.ACTION_POINTER_DOWN) {
            pointer.cancel()
            view.removeCallbacks(flush)
            claimed = true
            active = true
            sample(event, BEGIN)
            return true
        }
        if (!claimed || !active) return claimed
        when (event.actionMasked) {
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_MOVE -> sample(event, MOVE)
            MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP -> {
                if (Build.VERSION.SDK_INT >= 33 && event.flags and MotionEvent.FLAG_CANCELED != 0) {
                    cancel()
                } else {
                    active = false
                    setDragging(false)
                    when (send(END)) {
                        WAIT -> view.postDelayed(flush, 280)
                        HAPTIC -> sink.onHaptic()
                    }
                }
            }
        }
        return true
    }

    private fun sample(event: MotionEvent, action: Int) {
        if (event.pointerCount !in 2..4) return cancel()
        val xy = FloatArray(2 * event.pointerCount)
        var x = 0f
        var y = 0f
        for (i in 0 until event.pointerCount) {
            xy[2 * i] = event.getX(i) / density
            xy[2 * i + 1] = event.getY(i) / density
            x += event.getX(i) / event.pointerCount
            y += event.getY(i) / event.pointerCount
        }
        setDragging(send(action, xy) == DRAG)
        if (dragging) {
            pointer.nudgeRelativeOrPointer(x - lastX, y - lastY, event.eventTime - lastTime)
        }
        lastX = x
        lastY = y
        lastTime = event.eventTime
    }
}
