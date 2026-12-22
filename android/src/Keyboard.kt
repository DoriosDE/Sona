package de.sona.ime

import android.content.res.Configuration
import android.graphics.Color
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
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.widget.*
import java.io.File
import android.content.SharedPreferences
import java.util.zip.ZipInputStream

class Keyboard : InputMethodService() {
    private class Turn(val editor: InputConnection, val mode: Mode) {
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
    private val worker=Account.worker
    private val changed=SharedPreferences.OnSharedPreferenceChangeListener { _,key ->
        if(key=="provider"){discard();idle()}
        if(key?.startsWith("correction")==true && active==null)idle()
    }
    override fun onCreate(){super.onCreate();prefs.registerOnSharedPreferenceChangeListener(changed)}
    private val main=Handler(Looper.getMainLooper())
    private var active: Turn?=null
    private var restore: Restore?=null
    private var selStart=-1
    private var selEnd=-1
    private lateinit var preview: TextView
    private lateinit var record: Button
    private lateinit var cancel: Button
    private lateinit var status: TextView
    private lateinit var toggle: Button
    private lateinit var controls: LinearLayout
    private lateinit var picker: ScrollView
    private lateinit var level: Level
    private lateinit var enter: Button
    private var keys=emptyList<Button>()

    override fun onEvaluateFullscreenMode()=false
    override fun onCreateInputView(): View {
        discard()
        val panel=LinearLayout(this).apply {
            orientation=LinearLayout.VERTICAL
            setPadding(dp(14),dp(10),dp(14),dp(12))
        }
        val top=LinearLayout(this).apply{gravity=Gravity.CENTER_VERTICAL}
        status=label("",13,mint).apply{maxLines=1;ellipsize=TextUtils.TruncateAt.END}
        level=Level(this).apply{visibility=View.GONE}
        val state=LinearLayout(this).apply{orientation=LinearLayout.VERTICAL;gravity=Gravity.CENTER_VERTICAL}
        state.addView(status,-1,-2)
        state.addView(level,LinearLayout.LayoutParams(-1,dp(20)).apply{topMargin=dp(4)})
        toggle=action("",slate,Color.WHITE){switchCorrection()}.apply {
            textSize=13f
            maxLines=1
            maxWidth=dp(180)
            ellipsize=TextUtils.TruncateAt.END
        }
        top.addView(state,LinearLayout.LayoutParams(0,-2,1f))
        top.addView(toggle,LinearLayout.LayoutParams(-2,dp(48)).apply{leftMargin=dp(8)})
        panel.addView(top,-1,-2)
        controls=LinearLayout(this).apply{orientation=LinearLayout.VERTICAL}
        preview=label("",19,Color.WHITE).apply {
            // Grows with the text. Bottom gravity keeps the newest words visible beyond the last line.
            maxLines=if(resources.configuration.orientation==Configuration.ORIENTATION_LANDSCAPE)2 else 4
            gravity=Gravity.BOTTOM
            setPadding(0,dp(10),0,dp(14))
        }
        controls.addView(preview,-1,-2)
        val row=LinearLayout(this)
        val back=action("Wechsel",slate,Color.WHITE) {
            discard()
            if(!switchToPreviousInputMethod()) imm.showInputMethodPicker()
        }
        back.contentDescription="Zur vorherigen Tastatur"
        cancel=action("Abbruch",slate,Color.WHITE) {
            if(active==null && restore!=null)restoreOriginal() else {discard();idle("Abgebrochen")}
        }
        record=action("Start",mint,ink) {
            val t=active
            if(t==null) begin()
            else if(!t.stopped) {
                t.stopTime=elapsedRealtime()
                t.stopped=true
                buzz(record,HapticFeedbackConstants.GESTURE_END)
                level.visibility=View.GONE
                status.text="Aufnahme beendet"
                record.isEnabled=false
                record.text="Abschluss …"
            } else t.text?.let { text ->
                t.original=true
                deliver(t,text,null,null)
            }
        }
        row.addView(back,LinearLayout.LayoutParams(0,dp(54),1f))
        row.addView(record,LinearLayout.LayoutParams(0,dp(54),1.55f).apply{setMargins(dp(7),0,dp(7),0)})
        row.addView(cancel,LinearLayout.LayoutParams(0,dp(54),1f))
        controls.addView(row,-1,-2)
        controls.addView(editingKeys(),LinearLayout.LayoutParams(-1,-2).apply{topMargin=dp(7)})
        panel.addView(controls,-1,-2)
        picker=ScrollView(this).apply{visibility=View.GONE}
        panel.addView(picker,-1,-2)
        idle()
        // The system insets replace the padding of the view that takes them, so the panel needs a frame.
        return FrameLayout(this).apply {
            setBackgroundColor(ink)
            fitsSystemWindows=true
            addView(panel,-1,-2)
        }
    }

    /** Delete, space and enter work through the editor. Sona still never reads the field content. */
    private fun editingKeys(): LinearLayout {
        fun key(title:String,press:()->Unit)=action(title,slate,Color.WHITE,press).apply {
            maxLines=1
            ellipsize=TextUtils.TruncateAt.END
        }
        lateinit var delete:Button
        fun erase(){
            tap(delete)
            sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
        }
        delete=key("Löschen"){erase()}
        delete.setOnLongClickListener {
            val repeat=object:Runnable {
                override fun run(){
                    if(!delete.isPressed || !delete.isEnabled || !delete.isShown)return
                    erase()
                    delete.postDelayed(this,60)
                }
            }
            repeat.run()
            true
        }
        val space=key("Leerzeichen"){}
        space.setOnClickListener{tap(space);sendKeyChar(' ')}
        enter=key("Enter"){}
        enter.setOnClickListener {
            tap(enter)
            val action=enterAction()
            if(action==null)sendKeyChar('\n') else currentInputConnection?.performEditorAction(action)
        }
        keys=listOf(delete,space,enter)
        return LinearLayout(this).apply {
            addView(delete,LinearLayout.LayoutParams(0,dp(50),1f))
            addView(space,LinearLayout.LayoutParams(0,dp(50),1.55f).apply{setMargins(dp(7),0,dp(7),0)})
            addView(enter,LinearLayout.LayoutParams(0,dp(50),1f))
        }
    }

    /** The action the field asks for, such as search or send. Null means a plain enter key. */
    private fun enterAction():Int? {
        val options=currentInputEditorInfo?.imeOptions ?: return null
        val action=options and EditorInfo.IME_MASK_ACTION
        val plain=options and EditorInfo.IME_FLAG_NO_ENTER_ACTION!=0 ||
            action==EditorInfo.IME_ACTION_NONE || action==EditorInfo.IME_ACTION_UNSPECIFIED
        return if(plain)null else action
    }

    private fun tap(view:View)=view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
    /** Follows the touch feedback setting of the system. [effect] exists since Android 11. */
    private fun buzz(view:View,effect:Int)=view.performHapticFeedback(
        if(Build.VERSION.SDK_INT>=30)effect else HapticFeedbackConstants.LONG_PRESS)

    /** Holds the reached height during a dictation, so the keyboard does not jump when words change. */
    private fun show(text:String){
        preview.minLines=preview.lineCount.coerceIn(1,preview.maxLines)
        preview.text=text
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

    private fun idle(message:String?=null) {
        if(!::preview.isInitialized)return
        status.text=mode.badge
        level.visibility=View.GONE
        closePicker()
        preview.minLines=1
        val locked=blocked()
        preview.text=when {
            locked -> "Kein Diktat in diesem Feld"
            !allowed -> "Mikrofon in Sona freigeben"
            else -> message ?: "Bereit zum Diktieren"
        }
        record.text="●   Start"
        record.contentDescription=null
        record.background=box(mint)
        record.isEnabled=!locked && allowed
        record.alpha=if(record.isEnabled)1f else .45f
        val undo=restore!=null
        cancel.text=if(undo)"Original" else "Abbruch"
        cancel.contentDescription=if(undo)"Original wiederherstellen" else null
        cancel.isEnabled=undo
        cancel.alpha=if(undo)1f else .45f
        enter.text=enterAction()?.let{getTextForImeAction(it)} ?: "Enter"
        renderKeys()
    }
    /** The correction switch and the editing keys rest while a dictation runs. */
    private fun renderKeys() {
        keys.forEach {
            it.isEnabled=active==null
            it.alpha=if(it.isEnabled)1f else .45f
        }
        val on=Corrections.enabled(this)
        val styles=Corrections.styles(this)
        val choice=styles.size>1
        val style=Corrections.style(this).name
        toggle.text=when {
            !choice -> if(on)"Korrektur an" else "Korrektur aus"
            on -> "$style  ▾"
            else -> "Korrektur aus  ▾"
        }
        toggle.background=InsetDrawable(box(if(on)mint else slate,12),0,dp(6),0,dp(6))
        toggle.setPadding(dp(12),0,dp(12),0)
        toggle.setTextColor(if(on)ink else Color.WHITE)
        toggle.contentDescription=when {
            choice -> "Korrektur wählen, aktuell "+if(on)style else "aus"
            on -> "Korrektur ausschalten"
            else -> "Korrektur einschalten"
        }
        toggle.isEnabled=active==null
        toggle.alpha=if(toggle.isEnabled)1f else .6f
    }
    private fun discard() {
        active?.cancelled=true
        active=null
        restore=null
        if(::preview.isInitialized){
            preview.text=""
        }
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
        if(mode==Mode.CLOUD)prepare {
            Account.restore(this)
            Bridge.cloudWarmUp()
        }
        if(mode==Mode.OPENAI || Corrections.usesOpenAi(this))prepare {OpenAi.restore(this)}
    }
    private fun prepare(work:()->Unit)=worker.execute {
        try {work()} catch(_:LinkageError) {} catch(_:Exception) {}
    }
    override fun onFinishInputView(finishingInput:Boolean){discard();super.onFinishInputView(finishingInput)}
    override fun onFinishInput(){discard();super.onFinishInput()}
    override fun onWindowHidden(){discard();super.onWindowHidden()}
    override fun onWindowShown(){super.onWindowShown();if(active==null)idle()}
    override fun onDestroy(){discard();prefs.unregisterOnSharedPreferenceChangeListener(changed);super.onDestroy()}

    /** Positions only. Sona never reads the field content. */
    override fun onUpdateSelection(oldSelStart:Int,oldSelEnd:Int,newSelStart:Int,newSelEnd:Int,candidatesStart:Int,candidatesEnd:Int) {
        super.onUpdateSelection(oldSelStart,oldSelEnd,newSelStart,newSelEnd,candidatesStart,candidatesEnd)
        selStart=newSelStart
        selEnd=newSelEnd
        val r=restore ?: return
        if(newSelStart!=r.end || newSelEnd!=r.end){
            restore=null
            if(active==null)idle("Eingefügt")
        }
    }

    private fun begin() {
        if(blocked() || !allowed){idle();return}
        val t=Turn(currentInputConnection ?: return,mode)
        restore=null
        active=t
        status.text=t.mode.badge
        preview.text=when(t.mode){
            Mode.MOCK, Mode.CLOUD, Mode.OPENAI -> "Mikrofon starten …"
            Mode.VOSK -> "Sprachmodell laden …"
        }
        cancel.text="Abbruch"
        cancel.isEnabled=true
        cancel.alpha=1f
        record.isEnabled=false
        record.text="Lädt …"
        renderKeys()
        worker.execute {
            try {
                capture(t)
            } catch(_:LinkageError) {
                fail(t,"Native Bibliothek fehlt")
            } catch(e:Exception) {
                fail(t,when(e.message){
                    "no speech recognized","no audio supplied" -> "Keine Sprache erkannt"
                    "audio queue full; retry this frame or cancel" -> "Gerät überlastet"
                    "storage","secure credential storage unavailable, locked or invalid" -> "Schlüsselspeicher prüfen"
                    "login","missing or invalid authorization" -> "Zugang in Sona prüfen"
                    "server refused the request (HTTP 403)" -> "Voice-Zugriff verweigert"
                    "server refused the request (HTTP 429)" -> "Limit erreicht · später versuchen"
                    "transport failed","operation timed out" -> "Verbindung fehlgeschlagen"
                    "mic" -> "Mikrofon nicht verfügbar"
                    else -> "Aufnahme fehlgeschlagen"
                },if(t.mode==Mode.OPENAI)voiceFailure() else "")
            }
        }
    }
    /** Worker thread. OpenAI's error code for the failed dictation, if any. */
    private fun voiceFailure()=try{Bridge.openaiVoiceFailure()}catch(_:Exception){""}catch(_:LinkageError){""}
    private fun fail(t:Turn,msg:String,reason:String="")=main.post {
        if(active===t){
            discard()
            idle(msg)
            if(reason.isNotEmpty())status.text="Grund: $reason"
        }
    }

    /** Main thread. Inserts exactly once per dictation: corrected text, or else the original. */
    private fun deliver(t:Turn,original:String,corrected:String?,problem:String?,correction:Long?=null,reason:String?=null) {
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
        idle(when {
            !ok -> "Einfügen fehlgeschlagen"
            problem==Corrections.unavailable -> "Modell nicht verfügbar · Original eingefügt"
            problem!=null -> "Korrektur nicht verfügbar · Original eingefügt"
            t.original -> "Original eingefügt"
            corrected!=null -> "Korrigiert eingefügt"
            else -> "Eingefügt"
        })
        if(ok && reason!=null)status.text="Grund: $reason"
        if(ok)Account.lastTimes="Erste Vorschau nach ${t.previewTime?.let{"$it ms"}?:"–"}\n"+
            "Stopp bis Text $total ms"+(correction?.let{", davon Korrektur $it ms"} ?: "")
    }

    private fun restoreOriginal() {
        val r=restore ?: return
        restore=null
        val valid=currentInputConnection===r.editor && selStart==r.end && selEnd==r.end
        if(!valid){idle("Original nicht mehr wiederherstellbar");return}
        r.editor.beginBatchEdit()
        val ok=try {
            r.editor.setComposingRegion(r.start,r.end) && r.editor.commitText(r.original,1)
        } finally {r.editor.endBatchEdit()}
        idle(if(ok)"Original wiederhergestellt" else "Wiederherstellen fehlgeschlagen")
    }

    private fun switchCorrection() {
        if(active!=null)return
        if(Corrections.styles(this).size>1){
            if(picker.visibility==View.VISIBLE)idle() else openPicker()
        }else if(Corrections.enabled(this)){
            Corrections.disable(this)
            idle("Korrektur aus")
        }else{
            Corrections.enable(this)
            idle("Korrektur an · "+Corrections.reviser(this).badge)
        }
    }

    /** Takes the place of the keys, so the keyboard keeps its height and needs no extra window. */
    private fun openPicker() {
        val on=Corrections.enabled(this)
        val current=Corrections.style(this).id
        val list=LinearLayout(this).apply{orientation=LinearLayout.VERTICAL}
        fun entry(title:String,chosen:Boolean,pick:()->Unit)=list.addView(
            action(if(chosen)"✓   $title" else title,if(chosen)mint else slate,if(chosen)ink else Color.WHITE,pick).apply {
                isSelected=chosen
                contentDescription=title
            },LinearLayout.LayoutParams(-1,dp(48)).apply{if(list.childCount>0)topMargin=dp(4)})
        entry("Aus",!on){
            Corrections.disable(this)
            idle("Korrektur aus")
        }
        Corrections.styles(this).forEach { style ->
            entry(style.name,on && style.id==current){
                Corrections.useStyle(this,style.id)
                Corrections.enable(this)
                idle("Korrektur an · "+style.name)
            }
        }
        picker.removeAllViews()
        picker.addView(list)
        picker.layoutParams=picker.layoutParams.apply{height=controls.height}
        controls.visibility=View.GONE
        picker.visibility=View.VISIBLE
        picker.scrollTo(0,0)
        status.text="Korrektur wählen"
    }
    private fun closePicker() {
        picker.visibility=View.GONE
        controls.visibility=View.VISIBLE
    }

    private fun capture(t:Turn) {
        if(t.cancelled)return
        var language="de"
        val diagnostics=t.mode==Mode.CLOUD && prefs.getBoolean("diagnostics",false)
        if(diagnostics)Account.lastReport=""
        when(t.mode){
            Mode.CLOUD -> {
                Account.restore(this)
                if(t.cancelled || mode!=t.mode)return
                language=Bridge.cloudStart(diagnostics,systemLanguageTag())
            }
            Mode.OPENAI -> {
                OpenAi.restore(this)
                if(t.cancelled || mode!=t.mode)return
                language=Bridge.openaiStart(systemLanguageTag())
            }
            Mode.MOCK -> Bridge.start("")
            Mode.VOSK -> {
                val path=modelPath()
                if(t.cancelled)return
                Bridge.start(path)
            }
        }
        if(Corrections.usesOpenAi(this))Bridge.openaiWarmUp()
        val source=when(t.mode){
            Mode.CLOUD, Mode.OPENAI -> "${t.mode.title} ($language)"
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
                        preview.text="Jetzt sprechen …"
                        level.clear()
                        level.visibility=View.VISIBLE
                        buzz(record,HapticFeedbackConstants.CONFIRM)
                        record.background=box(0xffffb399.toInt())
                        record.isEnabled=true
                        record.text="■   Stopp"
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
                    loudest=maxOf(loudest,Level.of(samples,n))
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
                        val phase=if(connected)source else "verbinde …"
                        main.post {
                            if(active===t && !t.stopped){
                                status.text="Aufnahme $time · $phase"
                                if(diagnostics && text.isNotEmpty() && t.firstDisplay==null)t.firstDisplay=elapsedRealtime()-start
                                show(text.ifBlank{"Jetzt sprechen …"})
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
                    val report=Bridge.takeReport()
                    main.post {
                        if(!t.cancelled && prefs.getBoolean("diagnostics",false)){
                            val display=t.firstDisplay?.let{"$it ms"}?:"keine"
                            Account.lastReport="language=$language\n"+report+"\n\nErste Vorschau ab Mikrofonstart · "+display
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
                status.text="Korrigiere mit ${Corrections.reviser(this).badge} …"
                show(result)
                record.background=box(mint)
                record.text="Original"
                record.contentDescription="Original sofort einfügen"
                record.isEnabled=true
                record.alpha=1f
            }
        }
        val started=elapsedRealtime()
        var corrected:String?=null
        var problem:String?=null
        var begun=false
        try {
            Corrections.start(this,result,language)
            begun=true
            while(!t.cancelled && !t.original){
                val r=Bridge.correctPoll()
                if(r.isNotEmpty()){corrected=r;break}
                Thread.sleep(20)
            }
        } catch(e:Exception){
            problem=e.message ?: "error"
        } finally {
            Bridge.correctCancel()
        }
        val reason=problem?.let{Corrections.reason(it,begun)}

        if(problem==Corrections.unavailable)Corrections.disable(this)
        if(t.cancelled || t.original)return
        val took=elapsedRealtime()-started
        val params=if(begun)try{Bridge.correctParameters()}catch(_:Exception){""} else ""
        val summary=params.ifEmpty{"Keine Anfrage gestartet"}
        Corrections.lastReport="$summary\nGesamtdauer $took ms\n"+(reason ?: "Erfolgreich")
        main.post {deliver(t,result,corrected,problem,if(corrected!=null)took else null,reason)}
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
