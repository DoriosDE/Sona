package de.sona.ime

import android.app.Activity
import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.RippleDrawable
import android.view.Gravity
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.*

internal typealias Params = LinearLayout.LayoutParams

/** The build has no generated R class. */
internal fun Context.iconId(name:String)=resources.getIdentifier("ic_$name","drawable",packageName)
internal fun Context.icon(name:String,color:Int)=ImageView(this).apply {
    setImageResource(iconId(name))
    imageTintList=ColorStateList.valueOf(color)
    scaleType=ImageView.ScaleType.CENTER
    importantForAccessibility=View.IMPORTANT_FOR_ACCESSIBILITY_NO
}
internal fun Context.ripple(content:Drawable?,radius:Int,color:Int)=RippleDrawable(
    ColorStateList.valueOf(color and 0xffffff or 0x28000000),content,box(Color.WHITE,radius))

/** Colors of the app and the keyboard. Follows the light or dark mode of the system. */
internal open class Palette(c:Context) {
    val night=c.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK==Configuration.UI_MODE_NIGHT_YES
    private fun pick(light:Long,dark:Long)=(if(night)dark else light).toInt()
    val ground=pick(0xfff3f6f2,0xff0f191b)
    val surface=pick(0xffffffff,0xff1a282b)
    val text=pick(0xff172d32,0xffe7f0ed)
    val muted=pick(0xff4a6064,0xffa5b8b5)
    val line=pick(0xffdfe6e1,0xff2b3c40)
    val quiet=pick(0xffe8eee9,0xff24363a)
    val strong=pick(0xff172d32,0xffa6f3c7)
    val onStrong=pick(0xffffffff,0xff172d32)
    val accent=pick(0xff1c6b58,0xffa6f3c7)
    val warn=pick(0xff8a4b00,0xffffd08a)
    val warnGround=pick(0xfffdeccf,0xff3b2c12)
}

/** Building blocks of the setup pages. */
internal class Ui(private val c:Activity):Palette(c) {
    private val medium=Typeface.create("sans-serif-medium",Typeface.NORMAL)

    fun label(value:String,size:Int=16,color:Int=text,strong:Boolean=false)=c.label(value,size,color).apply {
        if(strong)typeface=medium
    }
    fun note(value:String,color:Int=muted)=label(value,14,color)
    fun heading(value:String)=label(value,16,strong=true).apply{isAccessibilityHeading=true}

    fun icon(name:String,color:Int=text)=c.icon(name,color)
    fun iconButton(name:String,title:String,click:()->Unit)=icon(name).apply {
        importantForAccessibility=View.IMPORTANT_FOR_ACCESSIBILITY_YES
        contentDescription=title
        background=ripple(null,24)
        setOnClickListener{click()}
    }
    fun badge(name:String,ok:Boolean)=icon(name,if(ok)ink else warn).apply {
        background=c.box(if(ok)mint else warnGround,24)
    }

    private fun ripple(content:Drawable?,radius:Int)=c.ripple(content,radius,text)

    fun button(value:String,primary:Boolean,click:()->Unit)=c.action(value,0,if(primary)onStrong else text,click).apply {
        typeface=medium
        stateListAnimator=null
        minHeight=c.dp(48)
        minimumHeight=c.dp(48)
        setPadding(c.dp(12),c.dp(8),c.dp(12),c.dp(8))
        background=ripple(c.box(if(primary)strong else quiet,14),14)
    }
    /** A quiet action at the end of a row. */
    fun rowAction(value:String,title:String,click:()->Unit)=c.action(value,0,accent,click).apply {
        typeface=medium
        stateListAnimator=null
        minWidth=c.dp(48)
        minimumWidth=c.dp(48)
        contentDescription=title
        setPadding(c.dp(8),0,c.dp(8),0)
        background=ripple(null,14)
    }
    /** Side by side, or stacked with a large system font. */
    fun buttons(vararg all:Button)=LinearLayout(c).apply {
        val stacked=c.resources.configuration.fontScale>1.3f
        orientation=if(stacked)LinearLayout.VERTICAL else LinearLayout.HORIZONTAL
        all.forEachIndexed { index,button ->
            addView(button,(if(stacked)Params(-1,-2) else Params(0,-2,1f)).apply {
                if(index>0){if(stacked)topMargin=c.dp(8) else leftMargin=c.dp(8)}
            })
        }
    }
    fun <T:View> enable(view:T,on:Boolean)=view.apply{isEnabled=on;alpha=if(on)1f else .45f}

    fun card(padded:Boolean=false)=LinearLayout(c).apply {
        orientation=LinearLayout.VERTICAL
        background=c.box(surface)
        clipToOutline=true
        if(padded)setPadding(c.dp(16),c.dp(16),c.dp(16),c.dp(16))
    }
    fun notice(value:String,button:String,click:()->Unit)=card(true).apply {
        background=c.box(warnGround)
        addView(label(value,16,warn))
        addView(button(button,true,click),Params(-2,-2).apply{topMargin=c.dp(12)})
    }
    /** Adds a row to a card, with a line above every row but the first. */
    fun LinearLayout.item(view:View){
        if(childCount>0)addView(View(c).apply{setBackgroundColor(line)},Params(-1,maxOf(1,c.dp(1))))
        addView(view,Params(-1,-2))
    }

    /** [key] identifies the row when the page is built again. */
    private fun row(key:String,start:View?,title:String,detail:String,end:View?,color:Int,lines:Int,click:()->Unit)=LinearLayout(c).apply {
        tag=key
        gravity=Gravity.CENTER_VERTICAL
        minimumHeight=c.dp(64)
        setPadding(c.dp(16),c.dp(12),c.dp(16),c.dp(12))
        background=ripple(null,0)
        setOnClickListener{click()}
        start?.let{addView(it,Params(-2,-2).apply{rightMargin=c.dp(16)})}
        addView(LinearLayout(c).apply {
            orientation=LinearLayout.VERTICAL
            addView(label(title,16,strong=true))
            if(detail.isNotEmpty())addView(note(detail,color).apply {
                maxLines=lines
                ellipsize=android.text.TextUtils.TruncateAt.END
            })
        },Params(0,-2,1f))
        end?.let{addView(it,Params(-2,-2).apply{leftMargin=c.dp(16)})}
    }
    fun link(key:String,icon:String,title:String,detail:String,warning:Boolean=false,click:()->Unit)=
        row(key,icon(icon),title,detail,icon("next",muted),if(warning)warn else muted,3,click)
    fun plain(key:String,title:String,detail:String,click:()->Unit)=
        row(key,null,title,detail,icon("next",muted),muted,6,click)
    fun step(title:String,done:Boolean,click:()->Unit)=
        row(title,icon(if(done)"check" else "warn",if(done)accent else warn),title,"",icon("next",muted),muted,1,click)

    fun radio(key:String,title:String,detail:String,on:Boolean,lines:Int=4,click:()->Unit)=
        row(key,mark(RadioButton(c),on),title,detail,null,muted,lines,click).apply{role(RadioButton::class.java,on)}
    fun switch(key:String,title:String,detail:String,on:Boolean,click:()->Unit)=
        row(key,null,title,detail,mark(Switch(c),on),muted,6,click).apply{role(Switch::class.java,on)}

    /** Only shows the state. The whole row takes the touch and reports the state to TalkBack. */
    private fun mark(view:CompoundButton,on:Boolean)=view.apply {
        isChecked=on
        isClickable=false
        isFocusable=false
        background=null
        importantForAccessibility=View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private fun View.role(type:Class<*>,on:Boolean){
        accessibilityDelegate=object:View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host:View,info:AccessibilityNodeInfo){
                super.onInitializeAccessibilityNodeInfo(host,info)
                info.className=type.name
                info.isCheckable=true
                info.isChecked=on
            }
        }
    }

    fun field(view:EditText,hint:String)=view.apply {
        this.hint=hint
        textSize=16f
        setTextColor(this@Ui.text)
        setHintTextColor(muted)
        setPadding(c.dp(14),c.dp(12),c.dp(14),c.dp(12))
        background=c.box(surface,14).apply{setStroke(maxOf(1,c.dp(1)),muted)}
    }
}
