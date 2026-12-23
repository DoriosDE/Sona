package de.sona.ime

import android.animation.ValueAnimator
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.content.Context
import android.content.SharedPreferences
import android.graphics.Typeface
import android.graphics.drawable.InsetDrawable
import android.inputmethodservice.InputMethodService
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock.elapsedRealtime
import android.text.InputType
import android.text.SpannableString
import android.text.TextUtils
import android.text.style.AbsoluteSizeSpan
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.View
import android.view.Window
import android.view.animation.DecelerateInterpolator
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.widget.*
import java.io.File
import java.util.zip.ZipInputStream

/** Both looks offer the same functions. */
internal enum class KeyboardLook(private val key:String) {
    COMPACT("keyboard.compact"), MINIMAL("keyboard.minimal");
    val title get()=t(key)
    val detail get()=t("$key-detail")
}
internal var Context.look:KeyboardLook
    get()=prefs.getString("keyboardLook",null).let{name->KeyboardLook.entries.firstOrNull{it.name==name}} ?: KeyboardLook.COMPACT
    set(value)=prefs.edit().putString("keyboardLook",value.name).apply()

class Keyboard : InputMethodService() {
    private class Turn(val editor: InputConnection, val mode: SpeechMode) {
        @Volatile var stopped=false
        @Volatile var cancelled=false
        /** The user took the original while the correction was running. */
        @Volatile var original=false
        var stopTime=0L
        var previewTime: Long?=null
        var firstDisplay: Long?=null
        /** Main thread only. Set once the confirmed text exists and a correction runs. */
        var text: String?=null
    }
    /** The corrected insertion. Valid only while the cursor stays right behind it. */
    private class Restore(val editor: InputConnection, val start:Int, val end:Int, val original:String)
    private val worker=Engine.worker
    private val changed=SharedPreferences.OnSharedPreferenceChangeListener { _,key ->
        if(key=="provider"){discard();idle()}
        if(key=="keyboardLook" && ::preview.isInitialized)setInputView(onCreateInputView())
        if(key?.startsWith("correction")==true && active==null)idle()
        if((key?.startsWith("rejected")==true || key?.startsWith("openaiModel")==true) && ::preview.isInitialized)render()
    }
    override fun onCreate(){super.onCreate();Texts.load(this);Corrections.seed(this);prefs.registerOnSharedPreferenceChangeListener(changed)}
    private val main=Handler(Looper.getMainLooper())
    private var active: Turn?=null
    private var restore: Restore?=null
    private var selStart=-1
    private var selEnd=-1
    private enum class Phase{IDLE,LOADING,RECORDING,FINISHING,CORRECTING}
    private var phase=Phase.IDLE
    /** The recognized text so far. */
    private var said=""
    /** Provider and language. */
    private var source=""
    private var message:String?=null
    private val fade=Runnable{if(active==null && restore==null){message=null;render()}}

    private lateinit var colors: Palette
    private val ground get()=if(colors.night)colors.surface else colors.line
    /** Buttons that are neither chosen nor the main action. */
    private val keyGround get()=if(colors.night)colors.line else colors.surface

    /** Correction and status, or the preview. Hidden while it has nothing to show. */
    private lateinit var line: LinearLayout
    private lateinit var toggle: Button
    private lateinit var picker: HorizontalScrollView
    private lateinit var preview: TextView
    private lateinit var status: TextView
    private lateinit var original: Button
    private lateinit var pen: ImageView
    private lateinit var cancel: ImageView
    private lateinit var space: ImageView
    private lateinit var delete: ImageView
    private lateinit var enter: ImageView
    private lateinit var record: LinearLayout
    private lateinit var mic: ImageView
    private lateinit var caption: TextView
    private lateinit var recording: LinearLayout
    private lateinit var level: LevelMeter
    private lateinit var link: TextView
    private var linking: ValueAnimator?=null
    private lateinit var clock: TextView

    override fun onEvaluateFullscreenMode()=false
    /** Android also calls this after a change of the system language. */
    override fun onCreateInputView(): View {
        discard()
        Texts.load(this)
        colors=Palette(this)
        val panel=LinearLayout(this).apply {
            orientation=LinearLayout.VERTICAL
            setPadding(dp(8),dp(8),dp(8),dp(8))
            addView(infoLine(),Params(-1,-2).apply{bottomMargin=dp(4)})
            addView(keyLine(),-1,-2)
        }
        idle()
        window.window?.let{systemBar(it)}
        // The system insets replace the padding of the view that takes them, so the panel needs a frame.
        return FrameLayout(this).apply {
            setBackgroundColor(ground)
            fitsSystemWindows=true
            addView(panel,-1,-2)
            // A view swapped in while the keyboard is open gets no insets by itself.
            addOnAttachStateChangeListener(object:View.OnAttachStateChangeListener{
                override fun onViewAttachedToWindow(view:View)=view.requestApplyInsets()
                override fun onViewDetachedFromWindow(view:View){}
            })
        }
    }

    /** The panel color continues behind the system bar, whose buttons need the matching contrast. */
    @Suppress("DEPRECATION")
    private fun systemBar(window:Window) {
        window.navigationBarColor=ground
        if(Build.VERSION.SDK_INT>=29)window.isNavigationBarContrastEnforced=false
        val light=View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        window.decorView.apply {
            systemUiVisibility=if(colors.night)systemUiVisibility and light.inv() else systemUiVisibility or light
        }
    }

    private fun infoLine():View {
        line=LinearLayout(this).apply {
            gravity=Gravity.CENTER_VERTICAL
            minimumHeight=dp(48)
            setPadding(dp(6),0,dp(6),0)
        }
        toggle=chip(""){openPicker()}
        picker=HorizontalScrollView(this).apply{isHorizontalScrollBarEnabled=false}
        preview=label("",17,colors.text).apply {
            // Grows with the text. Bottom gravity keeps the newest words visible beyond the last line.
            maxLines=if(resources.configuration.orientation==Configuration.ORIENTATION_LANDSCAPE)2 else 4
            gravity=Gravity.BOTTOM
        }
        status=label("",13,colors.muted).apply {
            maxLines=3
            ellipsize=TextUtils.TruncateAt.END
        }
        original=chip(t("overlay.keep-original")) {
            val t=active
            if(t==null)restoreOriginal() else t.text?.let { text ->
                t.original=true
                deliver(t,text,null,null)
            }
        }
        line.addView(toggle,Params(-2,dp(48)).apply{rightMargin=dp(8)})
        line.addView(picker,Params(0,dp(48),1f))
        line.addView(preview,Params(0,-2,1f))
        line.addView(status,Params(0,-2,1f))
        line.addView(original,Params(-2,dp(48)).apply{leftMargin=dp(8)})
        return line
    }

    /**
     * Android's history can name Sona itself as the previous keyboard. The system then reports a successful
     * switch although nothing happens. A single other keyboard is therefore chosen directly.
     */
    private fun leave(){
        val others=imm.enabledInputMethodList.filter{it.packageName!=packageName}
        try{others.singleOrNull()?.let{switchInputMethod(it.id);return}}catch(_:IllegalArgumentException){}
        if(switchToPreviousInputMethod())main.postDelayed(stillHere,500) else imm.showInputMethodPicker()
    }
    private val stillHere=Runnable{if(isInputViewShown)imm.showInputMethodPicker()}
    /** The microphone keeps its left edge in every phase. Keys that rest during a dictation make room for it. */
    private fun keyLine():View {
        val back=key("keyboard",t("keyboard.previous")) {
            discard()
            leave()
        }
        cancel=key("close",t("overlay.cancel")){discard();idle(t("keyboard.cancelled"))}
        pen=key("pen",""){if(picker.visibility==View.VISIBLE)idle() else openPicker()}
        editingKeys()
        recordKey()
        val minimal=look==KeyboardLook.MINIMAL
        return LinearLayout(this).apply {
            fun add(view:View)=addView(view,Params(dp(48),dp(52)))
            add(back)
            add(cancel)
            add(if(minimal)pen else space)
            addView(record,Params(0,dp(52),1f).apply{setMargins(dp(4),0,dp(4),0)})
            if(minimal)add(space)
            add(delete)
            add(enter)
        }
    }
    private fun key(icon:String,title:String,press:()->Unit)=icon(icon,colors.text).apply {
        importantForAccessibility=View.IMPORTANT_FOR_ACCESSIBILITY_YES
        contentDescription=title
        background=ripple(null,26,colors.text)
        setOnClickListener{press()}
    }
    private fun chip(title:String,press:()->Unit)=action(title,keyGround,colors.text,press).apply {
        textSize=14f
        maxLines=1
        minWidth=0
        minimumWidth=0
        maxWidth=dp(170)
        ellipsize=TextUtils.TruncateAt.END
        stateListAnimator=null
        paint(this,false)
    }
    /** Looks 34 dp high, but takes touches on the full height. */
    private fun paint(chip:Button,on:Boolean){
        val color=if(on)colors.onStrong else colors.text
        chip.background=InsetDrawable(ripple(box(if(on)colors.strong else keyGround,17),17,color),0,dp(7),0,dp(7))
        chip.setPadding(dp(12),0,dp(12),0)
        chip.setTextColor(color)
        chip.compoundDrawableTintList=ColorStateList.valueOf(color)
    }

    private fun recordKey(){
        mic=icon("mic",colors.onStrong)
        caption=label("",15,colors.text).apply {
            maxLines=2
            gravity=Gravity.CENTER
            ellipsize=TextUtils.TruncateAt.END
        }
        level=LevelMeter(this,colors.accent)
        link=label(t("overlay.connecting"),13,colors.muted).apply {
            isSingleLine=true
            visibility=View.GONE
        }
        clock=label("",13,colors.text).apply{fontFeatureSettings="tnum"}
        recording=LinearLayout(this).apply {
            gravity=Gravity.CENTER_VERTICAL
            addView(View(context).apply{background=box(if(colors.night)0xffff6b6b.toInt() else 0xffc6282b.toInt(),5)},Params(dp(10),dp(10)))
            addView(level,Params(0,dp(28),1f).apply{setMargins(dp(12),0,dp(12),0)})
            addView(link,Params(-2,-2).apply{rightMargin=dp(10)})
            addView(clock,-2,-2)
            addView(View(context).apply{background=box(colors.text,4)},Params(dp(16),dp(16)).apply{leftMargin=dp(10)})
        }
        record=object:LinearLayout(this){
            override fun getAccessibilityClassName():CharSequence=Button::class.java.name
        }.apply {
            gravity=Gravity.CENTER
            setPadding(dp(18),0,dp(18),0)
            addView(mic,-2,-2)
            addView(caption,-2,-2)
            addView(recording,-1,-1)
            setOnClickListener {
                val t=active
                if(t==null)begin() else if(phase==Phase.RECORDING) {
                    t.stopTime=elapsedRealtime()
                    t.stopped=true
                    buzz(record,HapticFeedbackConstants.GESTURE_END)
                    phase=Phase.FINISHING
                    render()
                }
            }
        }
    }

    private fun resetLink(){
        linking?.cancel()
        linking=null
        link.visibility=View.GONE
        link.alpha=1f
        link.layoutParams=Params(-2,-2).apply{rightMargin=dp(10)}
    }
    /** Fades out and hands its room to the level step by step. */
    private fun hideLink(){
        if(linking!=null || link.visibility!=View.VISIBLE)return
        val params=link.layoutParams as Params
        val width=link.width
        val margin=params.rightMargin
        linking=ValueAnimator.ofFloat(1f,0f).apply {
            duration=280
            interpolator=DecelerateInterpolator()
            addUpdateListener {
                val rest=it.animatedValue as Float
                link.alpha=rest
                params.width=(width*rest).toInt()
                params.rightMargin=(margin*rest).toInt()
                link.requestLayout()
            }
            start()
        }
    }

    /** Delete, space and enter work through the editor. Sona still never reads the field content. */
    private fun editingKeys() {
        fun erase(){
            typed(delete)
            sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
        }
        delete=key("delete",t("keyboard.delete")){erase()}
        delete.setOnLongClickListener {
            val repeat=object:Runnable {
                override fun run(){
                    if(!delete.isPressed || !delete.isShown)return
                    erase()
                    delete.postDelayed(this,60)
                }
            }
            repeat.run()
            true
        }
        space=key("space",t("keyboard.space")){typed(space);sendKeyChar(' ')}
        enter=key("enter","Enter") {
            typed(enter)
            val action=enterAction()
            if(action==null)sendKeyChar('\n') else currentInputConnection?.performEditorAction(action)
        }
    }
    private fun typed(key:View){
        key.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        if(message!=null && restore==null)idle()
    }

    /** The action the field asks for, such as search or send. Null means a plain enter key. */
    private fun enterAction():Int? {
        val options=currentInputEditorInfo?.imeOptions ?: return null
        val action=options and EditorInfo.IME_MASK_ACTION
        val plain=options and EditorInfo.IME_FLAG_NO_ENTER_ACTION!=0 ||
            action==EditorInfo.IME_ACTION_NONE || action==EditorInfo.IME_ACTION_UNSPECIFIED
        return if(plain)null else action
    }

    /** Follows the touch feedback setting of the system. [effect] exists since Android 11. */
    private fun buzz(view:View,effect:Int)=view.performHapticFeedback(
        if(Build.VERSION.SDK_INT>=30)effect else HapticFeedbackConstants.LONG_PRESS)

    /** Holds the reached height during a dictation, so the keyboard does not jump when words change. */
    private fun say(text:String){
        preview.minLines=preview.lineCount.coerceIn(1,preview.maxLines)
        said=text
        renderLine()
    }

    private fun blocked(): Boolean {
        val type=currentInputEditorInfo?.inputType ?: return true
        val variation=type and InputType.TYPE_MASK_VARIATION
        return when(type and InputType.TYPE_MASK_CLASS) {
            InputType.TYPE_CLASS_TEXT -> variation in listOf(InputType.TYPE_TEXT_VARIATION_PASSWORD,
                InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)
            else -> true
        }
    }

    /** Ends a dictation or the selection. A message disappears after a moment, unless the user needs to [keep] it. */
    private fun idle(text:String?=null,keep:Boolean=false) {
        if(!::preview.isInitialized)return
        phase=Phase.IDLE
        said=""
        source=""
        message=text
        main.removeCallbacks(fade)
        if(text!=null && !keep)main.postDelayed(fade,3000)
        preview.minLines=1
        picker.visibility=View.GONE
        render()
    }

    private fun View.seen(on:Boolean){visibility=if(on)View.VISIBLE else View.GONE}

    private fun locked()=when {
        blocked() -> t("keyboard.blocked")
        !allowed -> t("keyboard.allow-microphone")
        else -> null
    }
    /** Together with [renderLine] the only place that decides what each phase shows. */
    private fun render() {
        renderLine()
        renderKeys()
    }
    private fun renderLine() {
        val compact=look==KeyboardLook.COMPACT
        val busy=phase!=Phase.IDLE
        val picking=picker.visibility==View.VISIBLE
        val note=locked() ?: message
        val warning=if(busy || note!=null)null else accessWarning()

        toggle.seen(compact && !busy && !picking)
        preview.seen(busy && (compact || said.isNotEmpty()))
        status.seen(if(busy)compact && said.isEmpty() && source.isNotEmpty() else !picking && (compact || note!=null || warning!=null))
        original.seen(phase==Phase.CORRECTING || !busy && !picking && restore!=null)
        line.seen((0 until line.childCount).any{line.getChildAt(it).visibility==View.VISIBLE})

        preview.text=said.ifEmpty {
            t(when {
                phase!=Phase.LOADING -> "overlay.recording"
                active?.mode==SpeechMode.VOSK -> "keyboard.loading-model"
                else -> "keyboard.loading-microphone"
            })
        }
        preview.setTextColor(if(said.isEmpty())colors.muted else colors.text)
        status.text=if(busy)source else note ?: warning ?: mode.badge
        status.setTextColor(when {
            warning!=null -> colors.warn
            busy || note==null -> colors.muted
            else -> colors.text
        })
        status.gravity=Gravity.CENTER_VERTICAL or if(compact)Gravity.END else Gravity.START
        original.contentDescription=t(if(busy)"keyboard.original-now" else "keyboard.restore")
    }
    private fun renderKeys() {
        val busy=phase!=Phase.IDLE
        val on=Corrections.enabled(this)
        val style=Corrections.style(this).name
        toggle.text=if(on)style else t("correction.is-off")
        toggle.setCompoundDrawablesRelative(null,null,small("down"),null)
        toggle.compoundDrawablePadding=dp(6)
        paint(toggle,on)
        toggle.contentDescription=t("keyboard.correction","name" to if(on)style else t("start.correction-off"))
        pen.contentDescription=toggle.contentDescription
        pen.imageTintList=ColorStateList.valueOf(if(on)colors.accent else colors.text)

        cancel.seen(busy)
        listOf(pen,space,delete,enter).forEach{it.seen(!busy)}
        val action=enterAction()
        enter.setImageResource(iconId(when(action){
            null -> "enter"
            EditorInfo.IME_ACTION_SEARCH -> "search"
            EditorInfo.IME_ACTION_DONE -> "check"
            EditorInfo.IME_ACTION_PREVIOUS -> "back"
            else -> "send"
        }))
        enter.contentDescription=action?.let{getTextForImeAction(it)} ?: "Enter"

        mic.seen(!busy)
        recording.seen(phase==Phase.RECORDING)
        caption.text=when(phase){
            Phase.LOADING -> t("keyboard.loading")
            Phase.FINISHING -> t("overlay.finishing")
            Phase.CORRECTING -> correcting()
            else -> ""
        }
        caption.typeface=if(phase==Phase.CORRECTING)Typeface.DEFAULT else Typeface.DEFAULT_BOLD
        caption.seen(caption.text.isNotEmpty())
        record.contentDescription=when(phase){
            Phase.IDLE -> t("keyboard.start")
            Phase.RECORDING -> t("keyboard.stop")
            else -> caption.text.toString().replace('\n',' ')
        }
        record.background=ripple(box(if(busy)keyGround else colors.strong,26),26,if(busy)colors.text else colors.onStrong)
        record.isEnabled=phase==Phase.RECORDING || !busy && locked()==null
        record.alpha=if(busy || record.isEnabled)1f else .45f
    }
    /** The full model name needs its own line. */
    private fun correcting():CharSequence {
        val lead=t("overlay.correcting")
        return SpannableString("$lead\n${Corrections.modelName(this) ?: "OpenAI"} …").apply {
            setSpan(AbsoluteSizeSpan(12,true),0,lead.length,0)
            setSpan(StyleSpan(Typeface.BOLD),lead.length,length,0)
            setSpan(ForegroundColorSpan(colors.muted),0,lead.length,0)
        }
    }
    private fun small(name:String)=getDrawable(iconId(name))?.mutate()?.apply{setBounds(0,0,dp(16),dp(16))}

    private fun discard() {
        active?.cancelled=true
        active=null
        restore=null
    }
    override fun onStartInput(info:EditorInfo?,restarting:Boolean) {
        discard()
        selStart=info?.initialSelStart ?: -1
        selEnd=info?.initialSelEnd ?: -1
        super.onStartInput(info,restarting)
        idle()
    }
    override fun onStartInputView(info:EditorInfo?,restarting:Boolean) {
        super.onStartInputView(info,restarting)
        discard()
        idle()
        warmUp()
    }
    /**
     * Prepares the chosen services early. Failures surface when the user starts a dictation.
     * OpenAI is only read from storage here: every renewal replaces its refresh token, so it waits for [capture].
     */
    private fun warmUp() {
        if(blocked() || !allowed)return
        if(mode==SpeechMode.ANTHROPIC)prepare {
            AnthropicAccount.restore(this)
            Bridge.anthropicWarmUp()
        }
        if(mode==SpeechMode.OPENAI || Corrections.uses(this,CloudProvider.OPENAI))prepare {OpenAiAccount.restore(this)}
    }
    private fun prepare(work:()->Unit)=worker.execute {
        try {work()} catch(_:LinkageError) {} catch(_:Exception) {}
    }
    override fun onFinishInputView(finishingInput:Boolean){discard();super.onFinishInputView(finishingInput)}
    override fun onFinishInput(){discard();super.onFinishInput()}
    override fun onWindowHidden(){discard();super.onWindowHidden()}
    override fun onWindowShown(){super.onWindowShown();if(active==null)idle()}
    override fun onDestroy(){discard();main.removeCallbacks(stillHere);prefs.unregisterOnSharedPreferenceChangeListener(changed);super.onDestroy()}

    /** Positions only. Sona never reads the field content. */
    override fun onUpdateSelection(oldSelStart:Int,oldSelEnd:Int,newSelStart:Int,newSelEnd:Int,candidatesStart:Int,candidatesEnd:Int) {
        super.onUpdateSelection(oldSelStart,oldSelEnd,newSelStart,newSelEnd,candidatesStart,candidatesEnd)
        selStart=newSelStart
        selEnd=newSelEnd
        val r=restore ?: return
        if(newSelStart!=r.end || newSelEnd!=r.end){
            restore=null
            if(active==null)idle()
        }
    }

    private fun begin() {
        if(blocked() || !allowed){idle();return}
        if(account(mode)?.let{fault(it)}!=null){idle(t("error.login"));return}
        val t=Turn(currentInputConnection ?: return,mode)
        restore=null
        active=t
        idle()
        phase=Phase.LOADING
        render()
        worker.execute {
            try {
                capture(t)
            } catch(_:LinkageError) {
                fail(t,NO_LIBRARY)
            } catch(e:Exception) {
                account(t.mode)?.let{noteAccess(it,e.message ?: "")}
                // Fades like other messages, because the status then names the account.
                val named=e.message=="login" || e.message==DENIED
                fail(t,t(when(e.message){
                    "no speech recognized","no audio supplied" -> "error.no-speech"
                    "audio queue full; retry this frame or cancel" -> "keyboard.overloaded"
                    "storage","secure credential storage unavailable, locked or invalid" -> "error.storage"
                    "login",DENIED,"server refused the request (HTTP 403)" -> "error.login"
                    "server refused the request (HTTP 429)" -> "error.quota"
                    "transport failed","operation timed out" -> "error.network"
                    "mic" -> "error.microphone"
                    else -> "overlay.error"
                }),if(t.mode==SpeechMode.OPENAI)voiceFailure() else "",keep=!named)
            }
        }
    }
    /** Worker thread. OpenAI's error code for the failed dictation, if any. */
    private fun voiceFailure()=try{Bridge.openaiVoiceFailure()}catch(_:Exception){""}catch(_:LinkageError){""}
    private fun fail(t:Turn,msg:String,reason:String="",keep:Boolean=true)=main.post {
        if(active===t){
            discard()
            idle(if(reason.isEmpty())msg else msg+"\n"+t("keyboard.reason","reason" to reason),keep)
        }
    }

    /** Main thread. Inserts exactly once per dictation: corrected text, or else the original with the [reason]. */
    private fun deliver(t:Turn,original:String,corrected:String?,reason:String?,correction:Long?=null) {
        if(active!==t)return
        active=null
        if(t.mode!=mode || currentInputConnection!==t.editor || blocked() || !isInputViewShown){idle();return}
        val text=corrected ?: original
        val start=if(selStart>=0 && selEnd>=0) minOf(selStart,selEnd) else -1
        val ok=t.editor.commitText(text,1)
        val total=elapsedRealtime()-t.stopTime
        if(ok && corrected!=null && corrected!=original && start>=0)
            restore=Restore(t.editor,start,start+corrected.length,original)
        if(active!=null || currentInputConnection!==t.editor)return
        val result=when {
            !ok -> t("keyboard.insert-failed")
            reason!=null -> reason+" · "+t("overlay.original")
            t.original -> t("overlay.original")
            corrected!=null -> t("keyboard.corrected")
            else -> t("overlay.inserted")
        }
        idle(result,keep=!ok || reason!=null)
        if(ok)Engine.lastTimes=t("diagnostics.preview","time" to (t.previewTime?.let{"$it ms"} ?: "–"))+"\n"+
            if(correction==null)t("diagnostics.total","time" to "$total ms")
            else t("diagnostics.total-corrected","time" to "$total ms","correction" to "$correction ms")
    }

    private fun restoreOriginal() {
        val r=restore ?: return
        restore=null
        val valid=currentInputConnection===r.editor && selStart==r.end && selEnd==r.end
        if(!valid){idle(t("keyboard.restore-late"),keep=true);return}
        r.editor.beginBatchEdit()
        val ok=try {
            r.editor.setComposingRegion(r.start,r.end) && r.editor.commitText(r.original,1)
        } finally {r.editor.endBatchEdit()}
        idle(t(if(ok)"keyboard.restored" else "keyboard.restore-failed"),keep=!ok)
    }

    /** Takes the place of the status, so the keyboard needs no extra window. */
    private fun openPicker() {
        if(active!=null)return
        val on=Corrections.enabled(this)
        if(!on)correctionBlock()?.let{idle(it+"\n"+t("keyboard.in-app"));return}
        idle()
        val current=Corrections.style(this).id
        val list=LinearLayout(this)
        fun entry(title:String,chosen:Boolean,pick:()->Unit)=list.addView(chip(title,pick).apply {
            isSelected=chosen
            if(chosen){
                setCompoundDrawablesRelative(small("check"),null,null,null)
                compoundDrawablePadding=dp(6)
                picker.post{picker.scrollTo(maxOf(0,left-dp(48)),0)}
            }
            paint(this,chosen)
        },Params(-2,dp(48)).apply{if(list.childCount>0)leftMargin=dp(8)})
        entry(t("correction.off"),!on){
            Corrections.disable(this)
            chosen(t("correction.is-off"))
        }
        Corrections.styles(this).forEach { style ->
            entry(style.name,on && style.id==current){
                Corrections.useStyle(this,style.id)
                Corrections.enable(this)
                chosen(t("correction.is-on","style" to style.name))
            }
        }
        picker.removeAllViews()
        picker.addView(list)
        picker.scrollTo(0,0)
        picker.visibility=View.VISIBLE
        render()
    }
    /** The compact look already shows the choice on its button. */
    private fun chosen(text:String)=idle(if(look==KeyboardLook.MINIMAL)text else null)

    private fun capture(t:Turn) {
        if(t.cancelled)return
        var language="de"
        val diagnostics=t.mode==SpeechMode.ANTHROPIC && prefs.getBoolean("diagnostics",false)
        if(diagnostics)AnthropicAccount.lastReport=""
        when(t.mode){
            SpeechMode.ANTHROPIC -> {
                AnthropicAccount.restore(this)
                if(t.cancelled || mode!=t.mode)return
                language=Bridge.anthropicStart(diagnostics,systemLanguageTag())
            }
            SpeechMode.OPENAI -> {
                OpenAiAccount.restore(this)
                if(t.cancelled || mode!=t.mode)return
                language=Bridge.openaiStart(systemLanguageTag())
            }
            SpeechMode.MOCK -> Bridge.start("")
            SpeechMode.VOSK -> {
                val path=modelPath()
                if(t.cancelled)return
                Bridge.start(path)
            }
        }
        if(Corrections.uses(this,CloudProvider.OPENAI))Bridge.openaiWarmUp()
        val provider=when(t.mode){
            SpeechMode.ANTHROPIC, SpeechMode.OPENAI -> "${t.mode.title} ($language)"
            else -> t.mode.title
        }
        var finished=false
        try {
            // Record while the provider connects. Rust keeps the audio until then.
            if(t.cancelled || mode!=t.mode)return
            val min=AudioRecord.getMinBufferSize(16000,AudioFormat.CHANNEL_IN_MONO,AudioFormat.ENCODING_PCM_16BIT)
            check(min>0 && allowed){"mic"}
            val mic=AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION,16000,
                AudioFormat.CHANNEL_IN_MONO,AudioFormat.ENCODING_PCM_16BIT,maxOf(6400,min))
            try {
                check(mic.state==AudioRecord.STATE_INITIALIZED){"mic"}
                if(t.cancelled)return
                mic.startRecording()
                check(mic.recordingState==AudioRecord.RECORDSTATE_RECORDING){"mic"}
                val start=elapsedRealtime()
                main.post {
                    if(active===t){
                        level.clear()
                        clock.text="0:00"
                        resetLink()
                        source=provider
                        phase=Phase.RECORDING
                        render()
                        buzz(record,HapticFeedbackConstants.CONFIRM)
                    }
                }
                val samples=ShortArray(320)
                var last=""
                var update=0L
                var loudest=0f
                var metered=start
                var connected=false
                var received=start
                while(!t.cancelled && !t.stopped){
                    val n=mic.read(samples,0,samples.size,AudioRecord.READ_NON_BLOCKING)
                    val now=elapsedRealtime()
                    check(n>=0 && now-received<3000){"mic"}
                    if(n==0){Thread.sleep(8);continue}
                    received=now
                    if(t.cancelled || mode!=t.mode)return
                    val text=Bridge.push(samples,n)
                    loudest=maxOf(loudest,LevelMeter.of(samples,n))
                    if(now-metered>=60){
                        val value=loudest
                        loudest=0f
                        metered=now
                        main.post{if(active===t && !t.stopped)level.push(value)}
                    }
                    if(text.isNotEmpty() && t.previewTime==null)t.previewTime=now-start
                    if(text!=last || now-update>=250){
                        last=text
                        update=now
                        if(!connected)connected=Bridge.ready().isNotEmpty()
                        val seconds=(now-start)/1000
                        val time="%d:%02d".format(seconds/60,seconds%60)
                        val waiting=!connected
                        main.post {
                            if(active===t && !t.stopped){
                                clock.text=time
                                if(waiting)link.visibility=View.VISIBLE else hideLink()
                                if(diagnostics && text.isNotEmpty() && t.firstDisplay==null)t.firstDisplay=elapsedRealtime()-start
                                say(text.trim())
                            }
                        }
                    }
                }
            } finally {mic.release()}
            if(t.cancelled)return
            finished=true
            val result=Bridge.end(true)
            if(!Corrections.enabled(this) || t.cancelled){
                main.post {deliver(t,result,null,null)}
                return
            }
            correct(t,result,language)
        } finally {
            try {if(!finished)Bridge.end(false)}
            finally {
                if(diagnostics){
                    val report=Bridge.anthropicReport()
                    main.post {
                        if(!t.cancelled && prefs.getBoolean("diagnostics",false)){
                            val display=t.firstDisplay?.let{"$it ms"}?:t("diagnostics.never")
                            AnthropicAccount.lastReport="language=$language\n"+report+"\n\n"+t("diagnostics.display","time" to display)
                        }
                    }
                }
            }
        }
    }

    /** Worker thread. Runs only after a successful finish; the original stays insertable meanwhile. */
    private fun correct(t:Turn,result:String,language:String) {
        main.post {
            if(active===t){
                t.text=result
                phase=Phase.CORRECTING
                said=result
                render()
            }
        }
        val started=elapsedRealtime()
        var corrected:String?=null
        var problem:String?=null
        var begun=false
        val provider=Corrections.provider(this)
        try {
            Corrections.start(this,provider,result,language)
            begun=true
            while(!t.cancelled && !t.original){
                val r=Bridge.correctPoll()
                if(r.isNotEmpty()){corrected=r;noteAccess(provider,null);break}
                Thread.sleep(20)
            }
        } catch(e:Exception){
            problem=e.message ?: "error"
            noteAccess(provider,problem)
        } finally {
            Bridge.correctCancel()
        }
        val detail=problem?.let{Corrections.detail(it,begun)}
        if(problem==Corrections.unavailable)Corrections.disable(this)
        if(t.cancelled || t.original)return
        val took=elapsedRealtime()-started
        val params=if(begun)try{Bridge.correctParameters()}catch(_:Exception){""} else ""
        val summary=params.ifEmpty{t("diagnostics.no-request")}
        Corrections.lastReport=summary+"\n"+t("diagnostics.duration","time" to "$took ms")+"\n"+(detail ?: t("diagnostics.success"))
        main.post {deliver(t,result,corrected,problem?.let{Corrections.reason(it)},if(corrected!=null)took else null)}
    }

    private fun modelPath(): String = synchronized(Bridge) {
        val name="vosk-model-small-de-0.15"
        val dest=File(noBackupFilesDir,name)
        if(dest.isDirectory)return@synchronized dest.absolutePath
        val tmp=File(noBackupFilesDir,"unpacking")
        tmp.deleteRecursively()
        check(tmp.mkdirs())
        ZipInputStream(assets.open("model.zip")).use { zip ->
            while(true){
                val entry=zip.nextEntry ?: break
                if(entry.isDirectory)continue
                require(entry.name.startsWith("$name/"))
                val file=File(tmp,entry.name.removePrefix("$name/"))
                require(file.canonicalPath.startsWith(tmp.canonicalPath+"/"))
                file.parentFile!!.mkdirs()
                file.outputStream().use {zip.copyTo(it)}
            }
        }
        check(tmp.renameTo(dest))
        dest.absolutePath
    }
}
