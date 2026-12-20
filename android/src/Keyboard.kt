package de.sona.ime

import android.graphics.Color
import android.inputmethodservice.InputMethodService
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import android.os.SystemClock.elapsedRealtime
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.widget.*
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import android.content.SharedPreferences
import java.util.zip.ZipInputStream

class Keyboard : InputMethodService() {
    private class Turn(val editor: InputConnection, val mode: Mode, val edit:EditMode,
                       val model:String,val dictionary:String) {
        val aborted=AtomicBoolean(false)
        var output:Output?=null
        var showSuggestion=false
        @Volatile var stopped=false
        @Volatile var cancelled=false
        var stopTime=0L
        var previewTime: Long?=null
        var firstDisplay: Long?=null
    }
    private val worker=Account.worker
    private val changed=SharedPreferences.OnSharedPreferenceChangeListener { _,key ->
        if(key in listOf("provider","correction","correctionModel","dictionary")){discard();idle()}
    }
    override fun onCreate(){super.onCreate();prefs.registerOnSharedPreferenceChangeListener(changed)}
    private val main=Handler(Looper.getMainLooper())
    private var active: Turn?=null
    private lateinit var preview: TextView
    private lateinit var scroll:ScrollView
    private lateinit var correct:CheckBox
    private lateinit var compare:Button
    private lateinit var record: Button
    private lateinit var cancel: Button
    private lateinit var status: TextView

    override fun onEvaluateFullscreenMode()=false
    override fun onCreateInputView(): View {
        discard()
        val panel=LinearLayout(this).apply {
            orientation=LinearLayout.VERTICAL
            setPadding(dp(14),dp(10),dp(14),dp(12))
            setBackgroundColor(ink)
            fitsSystemWindows=true
        }
        status=label("",13,mint)
        panel.addView(status,-1,dp(26))
        preview=label("",19,Color.WHITE).apply {
            maxLines=1
            ellipsize=TextUtils.TruncateAt.START
            setHorizontallyScrolling(false)
            gravity=Gravity.CENTER_VERTICAL
        }
        scroll=ScrollView(this).apply{
            isFillViewport=true
            addView(preview,-1,-2)
        }
        panel.addView(scroll,-1,dp(54))
        correct=CheckBox(this).apply{setTextColor(Color.WHITE)}
        panel.addView(correct,-1,dp(44))
        compare=action("Original anzeigen",slate,Color.WHITE){
            active?.let{t->
                t.showSuggestion=!t.showSuggestion
                display(t)
            }
        }
        panel.addView(compare,-1,dp(44))
        val row=LinearLayout(this)
        val back=action("Wechsel",slate,Color.WHITE) {
            discard()
            if(!switchToPreviousInputMethod()) imm.showInputMethodPicker()
        }
        back.contentDescription="Zur vorherigen Tastatur"
        cancel=action("Abbruch",slate,Color.WHITE) {discard();idle("Abgebrochen")}
        record=action("Start",mint,ink) {
            val t=active
            if(t==null) begin()
            else if(t.output!=null)insert(t)
            else if(!t.stopped) {
                t.stopTime=elapsedRealtime()
                t.stopped=true
                record.isEnabled=false
                record.text="Abschluss …"
            }
        }
        row.addView(back,LinearLayout.LayoutParams(0,dp(54),1f))
        row.addView(record,LinearLayout.LayoutParams(0,dp(54),1.55f).apply{setMargins(dp(7),0,dp(7),0)})
        row.addView(cancel,LinearLayout.LayoutParams(0,dp(54),1f))
        panel.addView(row,-1,-2)
        idle()
        return panel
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
        status.text="SONA   /   ${mode.badge}"
        preview.maxLines=1
        preview.ellipsize=TextUtils.TruncateAt.START
        scroll.layoutParams=scroll.layoutParams.apply{height=dp(54)}
        compare.visibility=View.GONE
        correct.visibility=if(editMode==EditMode.OFF)View.GONE else View.VISIBLE
        correct.text="Korrektur · "+if(editMode==EditMode.CLAUDE)"Claude (Cloud)" else "Lokal"
        correct.isChecked=editMode!=EditMode.OFF
        correct.isEnabled=true
        val locked=blocked()
        preview.text=when {
            locked -> "Kein Diktat in diesem Feld"
            !allowed -> "Mikrofon in Sona freigeben"
            else -> message ?: "Bereit zum Diktieren"
        }
        record.text="●   Start"
        record.background=box(mint)
        record.isEnabled=!locked && allowed
        record.alpha=if(record.isEnabled)1f else .45f
        cancel.isEnabled=false
        cancel.alpha=.45f
    }
    private fun discard() {
        active?.aborted?.set(true)
        active?.output?.discard()
        active?.cancelled=true
        active=null
        if(::preview.isInitialized)preview.text=""
    }
    override fun onStartInput(info:EditorInfo?,restarting:Boolean) {
        discard()
        super.onStartInput(info,restarting)
        idle()
    }
    override fun onStartInputView(info:EditorInfo?,restarting:Boolean) {
        super.onStartInputView(info,restarting)
        discard()
        idle()
    }
    override fun onFinishInputView(finishingInput:Boolean){discard();super.onFinishInputView(finishingInput)}
    override fun onFinishInput(){discard();super.onFinishInput()}
    override fun onWindowHidden(){discard();super.onWindowHidden()}
    override fun onWindowShown(){super.onWindowShown();if(active==null)idle()}
    override fun onDestroy(){discard();prefs.unregisterOnSharedPreferenceChangeListener(changed);super.onDestroy()}

    private fun begin() {
        if(blocked() || !allowed){idle();return}
        val selected=if(correct.isChecked)editMode else EditMode.OFF
        val t=Turn(currentInputConnection ?: return,mode,selected,
            prefs.getString("correctionModel",defaultModel) ?: defaultModel,
            prefs.getString("dictionary","").orEmpty())
        correct.isEnabled=false
        active=t
        preview.text=when(t.mode){
            Mode.MOCK -> "Mikrofon starten …"
            Mode.VOSK -> "Sprachmodell laden …"
            Mode.CLOUD -> "Verbinde mit Anthropic …"
        }
        cancel.isEnabled=true
        cancel.alpha=1f
        record.isEnabled=false
        record.text="Lädt …"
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
                })
            }
        }
    }
    private fun fail(t:Turn,msg:String)=main.post {
        if(active===t){discard();idle(msg)}
    }

    private fun capture(t:Turn) {
        if(t.cancelled)return
        var language=""
        val diagnostics=t.mode==Mode.CLOUD && prefs.getBoolean("diagnostics",false)
        if(diagnostics)Account.lastReport=""
        when(t.mode){
            Mode.CLOUD -> {
                Account.restore(this)
                if(t.cancelled || mode!=t.mode)return
                language=Bridge.cloudStart(diagnostics,systemLanguageTag())
            }
            Mode.MOCK -> Bridge.start("")
            Mode.VOSK -> {
                val path=modelPath()
                if(t.cancelled)return
                Bridge.start(path)
            }
        }
        val badge=if(t.mode==Mode.CLOUD)"Anthropic · $language" else t.mode.badge
        var finished=false
        try {
            while(!t.cancelled && Bridge.ready().isEmpty())Thread.sleep(20)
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
                        record.background=box(0xffffb399.toInt())
                        record.isEnabled=true
                        record.text="■   Stopp"
                    }
                }
                val samples=ShortArray(320)
                var last=""
                var update=0L
                var received=start
                while(!t.cancelled && !t.stopped){
                    val n=mic.read(samples,0,samples.size,AudioRecord.READ_NON_BLOCKING)
                    val now=elapsedRealtime()
                    check(n>=0 && now-received<3000){"mic"}
                    if(n==0){Thread.sleep(8);continue}
                    received=now
                    if(t.cancelled || mode!=t.mode)return
                    val text=Bridge.push(samples,n)
                    if(text.isNotEmpty() && t.previewTime==null)t.previewTime=now-start
                    if(text!=last || now-update>=250){
                        last=text
                        update=now
                        val seconds=(now-start)/1000
                        main.post {
                            if(active===t && !t.stopped){
                                status.text="SONA   /   $badge   ·   Aufnahme   ${seconds}s"
                                if(diagnostics && text.isNotEmpty() && t.firstDisplay==null)t.firstDisplay=elapsedRealtime()-start
                                preview.text=text.ifBlank{"Jetzt sprechen …"}
                            }
                        }
                    }
                }
            } finally {mic.release()}
            if(t.cancelled)return
            finished=true
            val result=Bridge.end(true)
            if(t.cancelled)return
            if(t.edit==EditMode.OFF){
                main.post {
                    if(active===t){
                        t.output=Output(result,null)
                        insert(t)
                    }
                }
            }else{
                main.post {
                    if(active===t){
                        status.text="${t.edit.title} · Korrektur läuft …"
                        preview.text=result
                    }
                }
                var reason="Korrektur fehlgeschlagen"
                val suggestion=try {
                    if(t.edit==EditMode.CLAUDE)Account.restore(this)
                    if(t.cancelled || editMode!=t.edit)return
                    Bridge.correct(result,t.dictionary,t.edit.name,t.model,t.aborted)
                } catch(e:Exception){
                    reason=when(e.message){
                        "login","missing or invalid authorization","server refused the request (HTTP 401)" -> "Claude-Anmeldung prüfen"
                        "server refused the request (HTTP 403)" -> "Zugriff verweigert"
                        "server refused the request (HTTP 429)" -> "Limit erreicht"
                        "server refused the request (HTTP 404)" -> "Modell prüfen"
                        "operation timed out" -> "Zeitüberschreitung"
                        else -> "Korrektur fehlgeschlagen"
                    }
                    null
                } catch(_:LinkageError){null}
                main.post {
                    if(active!==t)return@post
                    if(!valid(t)){discard();idle();return@post}
                    t.output=Output(result,suggestion)
                    t.showSuggestion=suggestion!=null
                    correct.visibility=View.GONE
                    compare.visibility=if(suggestion!=null)View.VISIBLE else View.GONE
                    preview.maxLines=Int.MAX_VALUE
                    preview.ellipsize=null
                    scroll.layoutParams=scroll.layoutParams.apply{height=dp(104)}
                    record.isEnabled=true
                    record.background=box(mint)
                    display(t)
                    if(suggestion==null)status.text="$reason · Original"
                }
            }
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

    private fun valid(t:Turn)=active===t && !t.cancelled && t.mode==mode &&
        currentInputConnection===t.editor && !blocked() && isInputViewShown &&
        (t.edit==EditMode.OFF || t.edit==editMode)

    private fun display(t:Turn){
        val out=t.output ?: return
        val edited=t.showSuggestion && out.suggestion!=null
        preview.text=if(edited)out.suggestion else out.original
        scroll.scrollTo(0,0)
        status.text=if(edited)"${t.edit.title} · Vorschlag" else "Original"
        compare.text=if(edited)"Original anzeigen" else "Vorschlag anzeigen"
        record.text="Einfügen"
    }

    private fun insert(t:Turn){
        if(!valid(t)){discard();idle();return}
        val text=t.output?.take(t.showSuggestion) ?: return
        active=null
        val ok=t.editor.commitText(text,1)
        if(active==null && currentInputConnection===t.editor){
            idle(if(ok)"Eingefügt" else "Einfügen fehlgeschlagen")
            if(ok && t.edit==EditMode.OFF)
                status.text="Vorschau ${t.previewTime?.let{"$it ms"}?:"–"}   ·   Stopp bis Text ${elapsedRealtime()-t.stopTime} ms"
        }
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
