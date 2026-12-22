package de.sona.ime

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.view.View
import kotlin.math.log10
import kotlin.math.sqrt

/** Rolling microphone level, newest value on the right. Main thread only. */
internal class LevelMeter(c:Context,tint:Int):View(c) {
    private val paint=Paint(Paint.ANTI_ALIAS_FLAG).apply{color=tint}
    private val values=FloatArray(192)
    private var next=0
    init {importantForAccessibility=IMPORTANT_FOR_ACCESSIBILITY_NO}

    fun clear(){values.fill(0f);invalidate()}
    fun push(value:Float){
        values[next]=value
        next=(next+1)%values.size
        invalidate()
    }
    override fun onDraw(canvas:Canvas){
        val bar=context.dp(3).toFloat()
        val step=bar+context.dp(2)
        val count=minOf(values.size,(width/step).toInt())
        for(i in 0 until count){
            val tall=maxOf(bar,values[(next-count+i+values.size)%values.size]*height)
            // Anchored on the right, so the bars glide when the width changes.
            val left=width-(count-i)*step+(step-bar)
            val top=(height-tall)/2
            canvas.drawRoundRect(left,top,left+bar,top+tall,bar/2,bar/2,paint)
        }
    }

    companion object {
        /** Speech without gain control lies roughly between -55 and -15 dBFS. */
        fun of(samples:ShortArray,n:Int):Float {
            var sum=0.0
            for(i in 0 until n)sum+=samples[i].toDouble()*samples[i]
            val rms=sqrt(sum/maxOf(n,1))/32768
            return if(rms<=0.0)0f else ((20*log10(rms)+55)/40).toFloat().coerceIn(0f,1f)
        }
    }
}
