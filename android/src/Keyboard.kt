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
        if(key=="correction" && active==null && !choosing)idle()
    }
    override fun onCreate(){super.onCreate();prefs.registerOnSharedPreferenceChangeListener(changed)}
    private val main=Handler(Looper.getMainLooper())
    private var active: Turn?=null
    private var restore: Restore?=null
    private var selStart=-1
    private var selEnd=-1
    private var choosing=false
    private lateinit var preview: TextView
    private lateinit var record: Button
    private lateinit var cancel: Button
    private lateinit var status: TextView
    private lateinit var toggle: Button
    private lateinit var controls: LinearLayout
    private lateinit var chooser: ScrollView
    private lateinit var choices: LinearLayout

    override fun onEvaluateFullscreenMode()=false
    override fun onCreateInputView(): View {
        discard()
        val panel=LinearLayout(this).apply {
            orientation=LinearLayout.VERTICAL
            setPadding(dp(14),dp(10),dp(14),dp(12))
            setBackgroundColor(ink)
            fitsSystemWindows=true
        }
        val top=LinearLayout(this).apply{gravity=Gravity.CENTER_VERTICAL}
        status=label("",13,mint).apply{maxLines=1;ellipsize=TextUtils.TruncateAt.END}
        toggle=action("",slate,Color.WHITE){switchCorrection()}.apply{textSize=12f}
        top.addView(status,LinearLayout.LayoutParams(0,dp(30),1f))
        top.addView(toggle,LinearLayout.LayoutParams(-2,dp(30)).apply{leftMargin=dp(8)})
        panel.addView(top,-1,-2)
        controls=LinearLayout(this).apply{orientation=LinearLayout.VERTICAL}
        preview=label("",19,Color.WHITE).apply {
            maxLines=1
            ellipsize=TextUtils.TruncateAt.START
            setHorizontallyScrolling(false)
            gravity=Gravity.CENTER_VERTICAL
        }
        controls.addView(preview,-1,dp(54))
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
        panel.addView(controls,-1,-2)
        choices=LinearLayout(this).apply{orientation=LinearLayout.VERTICAL}
        chooser=ScrollView(this).apply{visibility=View.GONE;addView(choices,-1,-2)}
        panel.addView(chooser,-1,dp(108))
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
        renderToggle()
    }
    private fun renderToggle() {
        val on=Corrections.enabled(this)
        toggle.text=if(on)"Korrektur an" else "Korrektur aus"
        toggle.background=box(if(on)mint else slate,12)
        toggle.setTextColor(if(on)ink else Color.WHITE)
        toggle.contentDescription=if(on)"Korrektur ausschalten" else "Korrektur einschalten"
        toggle.isEnabled=active==null && !choosing
        toggle.alpha=if(toggle.isEnabled)1f else .6f
    }
    private fun discard() {
        active?.cancelled=true
        active=null
        restore=null
        if(::preview.isInitialized){
            closeChooser()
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
    }
    override fun onFinishInputView(finishingInput:Boolean){discard();super.onFinishInputView(finishingInput)}
    override fun onFinishInput(){discard();super.onFinishInput()}
    override fun onWindowHidden(){discard();super.onWindowHidden()}
    override fun onWindowShown(){super.onWindowShown();if(active==null && !choosing)idle()}
    override fun onDestroy(){discard();prefs.unregisterOnSharedPreferenceChangeListener(changed);super.onDestroy()}

    /** Positions only. Sona never reads the field content. */
    override fun onUpdateSelection(oldSelStart:Int,oldSelEnd:Int,newSelStart:Int,newSelEnd:Int,candidatesStart:Int,candidatesEnd:Int) {
        super.onUpdateSelection(oldSelStart,oldSelEnd,newSelStart,newSelEnd,candidatesStart,candidatesEnd)
        selStart=newSelStart
        selEnd=newSelEnd
        val r=restore ?: return
        if(newSelStart!=r.end || newSelEnd!=r.end){
            restore=null
            if(active==null && !choosing)idle("Eingefügt")
        }
    }

    private fun begin() {
        if(blocked() || !allowed){idle();return}
        val t=Turn(currentInputConnection ?: return,mode)
        restore=null
        active=t
        preview.text=when(t.mode){
            Mode.MOCK -> "Mikrofon starten …"
            Mode.VOSK -> "Sprachmodell laden …"
            Mode.CLOUD -> "Verbinde mit Anthropic …"
        }
        cancel.text="Abbruch"
        cancel.isEnabled=true
        cancel.alpha=1f
        record.isEnabled=false
        record.text="Lädt …"
        renderToggle()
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

    /** Main thread. Inserts exactly once per dictation: corrected text, or else the original. */
    private fun deliver(t:Turn,original:String,corrected:String?,problem:String?,correction:Long?=null,reason:String?=null) {
        if(active!==t)return
        active=null
        if(t.mode!=mode || currentInputConnection!==t.editor || blocked() || !isInputViewShown){idle();return}
        val text=corrected ?: original
        val start=if(selStart>=0 && selEnd>=0) minOf(selStart,selEnd) else -1
        val ok=t.editor.commitText(text,1)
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
        else if(ok){
            val times="Vorschau ${t.previewTime?.let{"$it ms"}?:"–"}   ·   Stopp bis Text ${elapsedRealtime()-t.stopTime} ms"
            status.text=correction?.let{"$times   ·   Korrektur $it ms"} ?: times
        }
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
        if(active!=null || choosing)return
        when {
            Corrections.enabled(this) -> {Corrections.disable(this);idle("Korrektur aus")}
            Corrections.model(this)!=null -> {Corrections.enable(this);idle("Korrektur an · ${Corrections.model(this)?.name}")}
            else -> openChooser()
        }
    }

    /** First switch-on: pick a model. Cancelling keeps the correction off. */
    private fun openChooser() {
        choosing=true
        controls.visibility=View.GONE
        chooser.visibility=View.VISIBLE
        status.text="SONA   /   Modell für die Korrektur"
        renderToggle()
        fill(Corrections.cached(this),"Modelle werden geladen …")
        worker.execute {
            val (models,note)=try {
                Corrections.refresh(this) to null
            } catch(e:Exception){
                Corrections.cached(this) to Corrections.problem(e.message)+" · gespeicherte Liste"
            } catch(_:LinkageError){
                Corrections.cached(this) to "Native Bibliothek fehlt"
            }
            main.post {if(choosing)fill(models,note ?: if(models.isEmpty())"Keine Modelle verfügbar" else null)}
        }
    }
    private fun fill(models:List<Model>,note:String?) {
        choices.removeAllViews()
        choices.addView(label("Nach Stopp geht nur der erkannte Text an Claude.",13,mint),-1,dp(28))
        note?.let{choices.addView(label(it,13,Color.WHITE),-1,dp(28))}
        models.forEach { m ->
            choices.addView(action(m.name,mint,ink){
                Corrections.choose(this,m)
                closeChooser()
                idle("Korrektur an · ${m.name}")
            },LinearLayout.LayoutParams(-1,dp(44)).apply{topMargin=dp(6)})
        }
        choices.addView(action("Abbrechen",slate,Color.WHITE){closeChooser();idle("Korrektur bleibt aus")},
            LinearLayout.LayoutParams(-1,dp(44)).apply{topMargin=dp(6)})
    }
    private fun closeChooser() {
        if(!choosing)return
        choosing=false
        chooser.visibility=View.GONE
        controls.visibility=View.VISIBLE
        choices.removeAllViews()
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
            val model=if(Corrections.enabled(this)) Corrections.model(this) else null
            if(model==null || t.cancelled){
                main.post {deliver(t,result,null,null)}
                return
            }
            correct(t,result,model,language)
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
    private fun correct(t:Turn,result:String,model:Model,language:String) {
        main.post {
            if(active===t){
                t.text=result
                status.text="SONA   /   Korrigiere …"
                preview.text=result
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
            Account.restore(this)
            Bridge.correctStart(model.json,result,language)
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
        if(reason!=null)Corrections.lastProblem=reason
        if(problem==Corrections.unavailable)Corrections.disable(this,forgetModel=true)
        if(t.cancelled || t.original)return
        val took=elapsedRealtime()-started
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
