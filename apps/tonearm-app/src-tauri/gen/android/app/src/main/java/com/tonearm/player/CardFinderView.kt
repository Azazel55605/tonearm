package com.tonearm.player

import android.animation.ValueAnimator
import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.os.Build
import android.os.SystemClock
import android.util.AttributeSet
import android.view.View
import android.view.animation.PathInterpolator
import androidx.core.content.ContextCompat
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.sin

/**
 * The viewfinder, drawn over the camera: a record whose label is the window for the code, as on
 * the printed cards. Level bars run around the label while it looks. When a card is found the
 * tonearm drops onto the record and the bars light up from the needle.
 */
class CardFinderView @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) :
    View(context, attrs) {
    private val density = resources.displayMetrics.density
    private fun color(id: Int) = ContextCompat.getColor(context, id)
    private fun dimen(id: Int) = resources.getDimension(id)

    private val vinyl = color(R.color.ta_plinth)
    private val line = color(R.color.ta_text_primary)
    private val quiet = color(R.color.ta_text_secondary)
    private val accent = color(R.color.ta_accent)
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val disc = Path()
    private val around = Path()
    private val tube = Path()
    private val part = RectF()
    private val ease = PathInterpolator(0.2f, 0f, 0f, 1f)

    /** Off when the system's animations are off: the record then stands still. */
    private val moving = Build.VERSION.SDK_INT < Build.VERSION_CODES.O || ValueAnimator.areAnimatorsEnabled()

    private var centreX = 0f
    private var centreY = 0f
    private var label = 0f
    private var edge = 0f
    private var pivotX = 0f
    private var pivotY = 0f
    private var armLength = 0f
    private var playAngle = 0f

    private var shownAt = 0L
    private var openAt = 0L
    private var foundAt = 0L

    /** The camera is running: uncover the picture. The record is already there by then. */
    fun open() {
        if (openAt != 0L) return
        openAt = SystemClock.uptimeMillis()
        invalidate()
    }

    /** Plays the found moment, then calls back. */
    fun found(done: () -> Unit) {
        if (foundAt != 0L) return
        foundAt = SystemClock.uptimeMillis()
        invalidate()
        postDelayed({ done() }, if (moving) FOUND_MS + HOLD_MS else HOLD_MS)
    }

    override fun onSizeChanged(w: Int, h: Int, oldW: Int, oldH: Int) {
        val wide = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
        val margin = dimen(R.dimen.ta_space_6)
        edge = min(w / 2f - margin, h * if (wide) WIDE_RADIUS else 0.3f)
        label = edge * 0.7f
        centreX = w / 2f
        centreY = h * if (wide) 0.5f else 0.45f
        disc.rewind()
        disc.fillType = Path.FillType.EVEN_ODD
        disc.addCircle(centreX, centreY, edge, Path.Direction.CW)
        disc.addCircle(centreX, centreY, label, Path.Direction.CW)
        // Larger than the screen, as the record grows into place.
        around.rewind()
        around.fillType = Path.FillType.EVEN_ODD
        around.addRect(-w * 0.5f, -h * 0.5f, w * 1.5f, h * 1.5f, Path.Direction.CW)
        around.addCircle(centreX, centreY, label, Path.Direction.CW)

        // The arm stands lower right, as on the cards. Its needle lands on the middle of the grooves.
        val groove = (label + edge) / 2
        val at = Math.toRadians(NEEDLE_DEGREES.toDouble())
        val x = centreX + groove * cos(at).toFloat()
        val y = centreY + groove * sin(at).toFloat()
        pivotX = centreX + edge * 0.93f
        pivotY = min(centreY + edge * 1.42f, h - margin * 1.5f)
        armLength = hypot(x - pivotX, y - pivotY)
        playAngle = Math.toDegrees(atan2(y - pivotY, x - pivotX).toDouble()).toFloat()
    }

    private fun progress(from: Long, length: Long): Float = when {
        from == 0L -> 0f
        !moving -> 1f
        else -> ease.getInterpolation(((SystemClock.uptimeMillis() - from) / length.toFloat()).coerceIn(0f, 1f))
    }

    override fun onDraw(canvas: Canvas) {
        if (shownAt == 0L) shownAt = SystemClock.uptimeMillis()
        val shown = progress(shownAt, SHOW_MS)
        val open = progress(openAt, SHOW_MS)
        val drop = progress(foundAt, DROP_MS)
        val lit = progress(if (foundAt == 0L) 0L else foundAt + DROP_MS / 2, FOUND_MS - DROP_MS / 2)
        val seconds = if (moving) (SystemClock.uptimeMillis() - shownAt) / 1000f else 0f

        canvas.save()
        val scale = 0.88f + 0.12f * shown
        canvas.scale(scale, scale, centreX, centreY)
        // Covered until the camera runs. Then the picture is dim, and clear inside the label.
        fill.color = alpha(vinyl, 1f - 0.42f * open)
        canvas.drawPath(around, fill)
        fill.color = alpha(vinyl, 1f - open)
        canvas.drawCircle(centreX, centreY, label, fill)
        fill.color = alpha(vinyl, 0.62f * shown)
        canvas.drawPath(disc, fill)
        grooves(canvas, shown)
        bars(canvas, seconds, shown, lit)
        canvas.restore()
        arm(canvas, seconds, shown, drop)
        if (moving && isAttachedToWindow) postInvalidateOnAnimation()
    }

    private fun grooves(canvas: Canvas, shown: Float) {
        stroke.strokeWidth = density
        for (i in 0..3) {
            stroke.color = alpha(line, (if (i == 0) 0.32f else 0.1f) * shown)
            canvas.drawCircle(centreX, centreY, edge - i * (edge - label) * 0.09f, stroke)
        }
        stroke.strokeWidth = 1.5f * density
        stroke.color = alpha(line, 0.55f * shown)
        canvas.drawCircle(centreX, centreY, label, stroke)
    }

    private fun bars(canvas: Canvas, seconds: Float, shown: Float, lit: Float) {
        val inner = label + (edge - label) * 0.14f
        val room = (edge - label) * 0.5f
        stroke.strokeWidth = (2 * PI.toFloat() * label / BARS * 0.46f).coerceAtLeast(density)
        for (i in 0 until BARS) {
            val degrees = i * 360f / BARS
            val turn = degrees / 360f
            // Two uneven waves travel round, so the bars read as music rather than a spinner.
            val wave = 0.5f + 0.5f * sin(2 * PI.toFloat() * (turn * 3 - seconds * 0.55f))
            val ripple = 0.5f + 0.5f * sin(2 * PI.toFloat() * (turn * 11 + seconds * 0.8f))
            var level = 0.12f + 0.55f * wave * (0.45f + 0.55f * ripple)
            // Light spreads both ways from the needle until it meets on the far side.
            val away = abs((degrees - NEEDLE_DEGREES + 540f) % 360f - 180f) / 180f
            val on = ((lit * 1.25f - away) / 0.25f).coerceIn(0f, 1f)
            level += (0.55f + 0.45f * ripple - level) * on
            val angle = Math.toRadians(degrees.toDouble())
            val cos = cos(angle).toFloat()
            val sin = sin(angle).toFloat()
            val end = inner + room * level * shown
            stroke.color = mix(alpha(quiet, 0.85f * shown), accent, on)
            canvas.drawLine(centreX + cos * inner, centreY + sin * inner, centreX + cos * end, centreY + sin * end, stroke)
        }
    }

    private fun arm(canvas: Canvas, seconds: Float, shown: Float, drop: Float) {
        // Waiting beside the record it drifts a little, then settles onto the groove.
        val rest = REST_DEGREES + 1.2f * sin(seconds * 1.7f)
        canvas.save()
        canvas.rotate(playAngle + rest * (1 - drop) + (1 - shown) * 12f, pivotX, pivotY)
        canvas.translate(pivotX, pivotY)
        // From here the arm lies along x, from its base at 0 to the needle.
        val length = armLength
        val elbowX = length * 0.68f
        val elbowY = length * 0.13f
        stroke.strokeWidth = length * 0.034f
        stroke.color = alpha(line, shown)
        tube.rewind()
        tube.moveTo(-length * 0.13f, -elbowY * 0.19f)
        tube.lineTo(elbowX, elbowY)
        tube.lineTo(length, 0f)
        canvas.drawPath(tube, stroke)
        // The counterweight continues the tube behind the base.
        stroke.strokeWidth = length * 0.085f
        canvas.drawLine(-length * 0.04f, -elbowY * 0.06f, -length * 0.15f, -elbowY * 0.22f, stroke)
        fill.color = alpha(line, shown)
        canvas.drawCircle(0f, 0f, length * 0.09f, fill)
        fill.color = alpha(vinyl, shown)
        canvas.drawCircle(0f, 0f, length * 0.036f, fill)
        // The headshell takes the accent as it lands.
        canvas.translate(length, 0f)
        canvas.rotate(Math.toDegrees(atan2(-elbowY, length - elbowX).toDouble()).toFloat())
        fill.color = mix(alpha(line, shown), accent, drop)
        part.set(-length * 0.075f, -length * 0.045f, length * 0.06f, length * 0.045f)
        canvas.drawRoundRect(part, length * 0.016f, length * 0.016f, fill)
        canvas.restore()
    }

    private fun alpha(color: Int, amount: Float) =
        Color.argb((Color.alpha(color) * amount.coerceIn(0f, 1f)).toInt(), Color.red(color), Color.green(color), Color.blue(color))

    private fun mix(from: Int, to: Int, amount: Float): Int {
        fun part(a: Int, b: Int) = (a + (b - a) * amount).toInt()
        return Color.argb(part(Color.alpha(from), Color.alpha(to)), part(Color.red(from), Color.red(to)),
            part(Color.green(from), Color.green(to)), part(Color.blue(from), Color.blue(to)))
    }

    companion object {
        /** The record's radius on a sideways screen, as a share of its height. */
        const val WIDE_RADIUS = 0.36f
        private const val BARS = 72
        /** Where the needle lands, clockwise from the right. */
        private const val NEEDLE_DEGREES = 38f
        /** How far the waiting arm stands off the record. */
        private const val REST_DEGREES = 19f
        private const val SHOW_MS = 420L
        private const val DROP_MS = 300L
        private const val FOUND_MS = 640L
        /** Long enough to read "Card found" once everything has settled. */
        private const val HOLD_MS = 160L
    }
}
