package de.sona.ime

import android.Manifest.permission.RECORD_AUDIO
import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.database.ContentObserver
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.*

internal fun Context.systemLanguageTag():String {
    val system=if(android.os.Build.VERSION.SDK_INT>=33)
        getSystemService(android.app.LocaleManager::class.java)?.systemLocales
    else null
    val locales=system ?: android.content.res.Resources.getSystem().configuration.locales
    return if(locales.isEmpty) "" else locales[0].toLanguageTag()
}

internal const val ink = 0xff172d32.toInt()
internal const val mint = 0xffa6f3c7.toInt()
internal fun Context.dp(n: Int) = (resources.displayMetrics.density*n).toInt()
internal fun Context.box(color: Int, radius: Int = 16) = GradientDrawable().apply {
    setColor(color)
    cornerRadius = dp(radius).toFloat()
}
internal fun Context.label(value: String, size: Int, color: Int = ink) = TextView(this).apply {
    text = value
    textSize = size.toFloat()
    setTextColor(color)
    gravity = Gravity.CENTER_VERTICAL
}
internal fun Context.action(value: String, bg: Int, fg: Int, click: () -> Unit) = Button(this).apply {
    isAllCaps = false
    text = value
    textSize = 15f
    typeface = Typeface.DEFAULT_BOLD
    background = box(bg)
    setTextColor(fg)
    setPadding(dp(6),0,dp(6),0)
    setOnClickListener { click() }
}
internal val Context.prefs get() = getSharedPreferences("sona", Context.MODE_PRIVATE)
internal val Context.allowed get() = checkSelfPermission(RECORD_AUDIO) == PERMISSION_GRANTED
internal val Context.imm get() = getSystemService(InputMethodManager::class.java)

/** One activity with a menu and its pages. */
class Setup : Activity() {
    private enum class Page(val title:String) {
        START("Sona"), ACCOUNTS("Konten"), SPEECH("Spracherkennung"), CORRECTION("Korrektur"), STYLE("Anweisung"),
        KEYBOARD("Tastatur"), DIAGNOSTICS("Diagnose")
    }
    private val ui by lazy{Ui(this)}
    private lateinit var accounts:AccountActions
    private lateinit var scroll:ScrollView
    private lateinit var head:LinearLayout
    /** Built again on every change. */
    private lateinit var live:LinearLayout
    /** Holds the input fields, which must survive a change. */
    private lateinit var fixed:LinearLayout
    private val path=ArrayList<Page>()
    private val page get()=path.last()
    /** The style on the page [Page.STYLE]. Null adds a new one. */
    private var editing:Int?=null
    private val test by lazy {
        ui.field(EditText(this),"Hier tippen und mit Sona diktieren").apply {
            minLines=3
            isSaveEnabled=false
            gravity=Gravity.TOP
        }
    }
    private var name:EditText?=null
    private var instruction:EditText?=null
    private val prefsChanged=SharedPreferences.OnSharedPreferenceChangeListener{_,_->render()}
    /** Switching the keyboard does not move the window focus. */
    private val keyboardChanged=object:ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(self:Boolean)=render()
    }

    override fun onCreate(state:Bundle?) {
        super.onCreate(state)
        Corrections.seed(this)
        if(Build.VERSION.SDK_INT>=29)window.isNavigationBarContrastEnforced=false
        path+=state?.getStringArrayList("path")?.map{Page.valueOf(it)} ?: listOf(Page.START)
        editing=state?.getInt("editing",-1)?.takeIf{it>=0}
        accounts=AccountActions(this){render()}
        fun column()=LinearLayout(this).apply{orientation=LinearLayout.VERTICAL}
        head=LinearLayout(this).apply {
            gravity=Gravity.CENTER_VERTICAL
            minimumHeight=dp(64)
            setPadding(dp(8),dp(4),dp(20),dp(4))
        }
        live=column()
        fixed=column()
        scroll=ScrollView(this).apply {
            addView(column().apply {
                setPadding(dp(20),dp(4),dp(20),dp(32))
                // Keeps the test field from taking the focus when a page opens.
                isFocusableInTouchMode=true
                addView(live)
                addView(fixed)
            })
        }
        // Shrinks the scroll view above the keyboard, which then scrolls to the focused field.
        setContentView(FrameLayout(this).apply {
            setBackgroundColor(ui.ground)
            fitsSystemWindows=true
            addView(column().apply {
                addView(head,-1,-2)
                addView(scroll,Params(-1,0,1f))
            },-1,-1)
        })
        build()
        prefs.registerOnSharedPreferenceChangeListener(prefsChanged)
        contentResolver.registerContentObserver(Settings.Secure.getUriFor(Settings.Secure.DEFAULT_INPUT_METHOD),false,keyboardChanged)
        accounts.load()
    }
    override fun onSaveInstanceState(state:Bundle) {
        super.onSaveInstanceState(state)
        state.putStringArrayList("path",ArrayList(path.map{it.name}))
        state.putInt("editing",editing ?: -1)
    }
    override fun onDestroy() {
        prefs.unregisterOnSharedPreferenceChangeListener(prefsChanged)
        contentResolver.unregisterContentObserver(keyboardChanged)
        super.onDestroy()
    }
    override fun onResume(){super.onResume();render()}
    override fun onWindowFocusChanged(hasFocus:Boolean){super.onWindowFocusChanged(hasFocus);if(hasFocus)render()}

    private fun open(next:Page){path+=next;build()}
    private fun leave(){path.removeAt(path.size-1);build()}
    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if(path.size==1){super.onBackPressed();return}
        if(page==Page.STYLE && styleChanged())
            AlertDialog.Builder(this).setTitle("Änderungen verwerfen?")
                .setMessage("Die Anweisung wurde noch nicht gespeichert.")
                .setNegativeButton("Weiter bearbeiten",null)
                .setPositiveButton("Verwerfen"){_,_->leave()}.show()
        else leave()
    }

    private fun build() {
        currentFocus?.let {
            imm.hideSoftInputFromWindow(it.windowToken,0)
            it.clearFocus()
        }
        val title=if(page==Page.STYLE)(if(editing==null)"Neue Anweisung" else "Anweisung bearbeiten") else page.title
        head.removeAllViews()
        if(path.size>1)head.addView(ui.iconButton("back","Zurück"){@Suppress("DEPRECATION") onBackPressed()},Params(dp(48),dp(48)))
        head.addView(ui.label(title,22,strong=true).apply{isAccessibilityHeading=true},
            Params(-1,-2).apply{leftMargin=dp(if(path.size>1)4 else 12)})
        if(Build.VERSION.SDK_INT>=28)head.accessibilityPaneTitle=title
        fixed.removeAllViews()
        name=null
        instruction=null
        when(page){
            Page.START -> startFields()
            Page.STYLE -> styleFields()
            Page.KEYBOARD -> tryFields("Ausprobieren")
            else -> {}
        }
        render()
        scroll.scrollTo(0,0)
    }

    private fun render() {
        val focused=(0 until live.childCount).firstNotNullOfOrNull{focusedKey(live.getChildAt(it))}
        live.removeAllViews()
        when(page){
            Page.START -> start()
            Page.SPEECH -> speech()
            Page.CORRECTION -> correction()
            Page.KEYBOARD -> keyboard()
            Page.ACCOUNTS -> accountCards()
            Page.DIAGNOSTICS -> diagnostics()
            Page.STYLE -> {}
        }
        // TalkBack stays on the row that was just used.
        if(focused!=null)live.findViewWithTag<View>(focused)?.let {
            it.post{it.performAccessibilityAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS,null)}
        }
    }
    private fun focusedKey(view:View):Any? {
        if(view.isAccessibilityFocused)return view.tag
        val group=view as? android.view.ViewGroup ?: return null
        return (0 until group.childCount).firstNotNullOfOrNull{focusedKey(group.getChildAt(it))}
    }
    private fun LinearLayout.put(view:View,top:Int=0)=addView(view,Params(-1,-2).apply{topMargin=dp(top)})

    // Start page

    private val active get()=imm.enabledInputMethodList.any{it.packageName==packageName}
    private val selected get()=Settings.Secure.getString(contentResolver,Settings.Secure.DEFAULT_INPUT_METHOD)?.startsWith("$packageName/")==true

    private fun state(r:CloudProvider)=if(r==CloudProvider.OPENAI)accounts.openai else accounts.claude
    /** Null also while the credential store has not been read yet. */
    private fun faultOf(r:CloudProvider)=fault(r,state(r).signedIn!=false)
    /** The detail of a row that needs the account: why it is locked, or else [detail]. */
    private fun lockText(r:CloudProvider,detail:String)=when(faultOf(r)){
        null -> detail
        else -> accountState(r)
    }
    private fun accountState(r:CloudProvider)=when {
        state(r).signedIn==null -> "Wird geprüft …"
        state(r).signedIn==false -> "Nicht angemeldet"
        else -> faultOf(r) ?: "Angemeldet"
    }
    private fun modelMissing()=Corrections.uses(this,CloudProvider.OPENAI) && faultOf(CloudProvider.OPENAI)==null && Corrections.modelName(this)==null

    private fun start() {
        val warning=accessWarning(::faultOf)
        val installed=allowed && active && selected
        val problem=when {
            allowed && active && !selected -> "Gerade ist eine andere Tastatur ausgewählt."
            !installed -> "Die Tastatur ist noch nicht eingerichtet."
            warning!=null -> warning
            modelMissing() -> "Für die Korrektur ist noch kein OpenAI-Modell gewählt."
            else -> ""
        }
        live.put(LinearLayout(this).apply {
            gravity=Gravity.CENTER_VERTICAL
            addView(ui.badge(if(problem.isEmpty())"check" else "warn",problem.isEmpty()),Params(dp(48),dp(48)).apply{rightMargin=dp(16)})
            addView(LinearLayout(context).apply {
                orientation=LinearLayout.VERTICAL
                addView(ui.label(if(problem.isEmpty())"Bereit zum Diktieren" else "Noch nicht bereit",18,strong=true))
                addView(ui.note(problem.ifEmpty{privacy()}))
            },Params(0,-2,1f))
        })
        if(!installed)with(ui) {
            live.put(card().apply {
                item(step(if(allowed)"Mikrofon freigegeben" else "Mikrofon freigeben",allowed){askMicrophone()})
                item(step(if(active)"Sona aktiviert" else "Tastatur aktivieren",active){startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))})
                item(step(if(selected)"Sona ausgewählt" else "Sona auswählen",selected){imm.showInputMethodPicker()})
            },20)
        }
        val signedIn=CloudProvider.entries.filter{state(it).signedIn==true && faultOf(it)==null}
        with(ui) {
            live.put(card().apply {
                item(link("accounts","user","Konten",when {
                    warning!=null -> warning
                    CloudProvider.entries.any{state(it).signedIn==null} -> "Wird geprüft …"
                    signedIn.isEmpty() -> "Nicht angemeldet"
                    else -> signedIn.joinToString(" und "){it.company}+" angemeldet"
                },warning!=null){open(Page.ACCOUNTS)})
                item(link("speech","mic","Spracherkennung",if(mode==SpeechMode.MOCK)"Mock · Testmodus" else account(mode)?.plan ?: mode.title){open(Page.SPEECH)})
                item(link("correction","pen","Korrektur",if(Corrections.enabled(this@Setup))Corrections.style(this@Setup).name+" · "+(Corrections.modelName(this@Setup) ?: "OpenAI-Modell fehlt") else "Aus",modelMissing()){open(Page.CORRECTION)})
                item(link("keyboard","keyboard","Tastatur",look.title){open(Page.KEYBOARD)})
                item(link("diagnostics","pulse","Diagnose","Zeiten, letzte Korrektur, Testmodus"){open(Page.DIAGNOSTICS)})
            },20)
        }
    }
    private fun startFields() {
        tryFields("Diktat ausprobieren")
        fixed.put(ui.note("Version "+packageManager.getPackageInfo(packageName,0).versionName),24)
    }
    private fun tryFields(title:String) {
        fixed.put(ui.heading(title),24)
        fixed.put(test,8)
    }
    private fun privacy():String {
        val audio=account(mode)?.let{"Deine Aufnahme geht an ${it.company}."}
        val text=Corrections.provider(this).takeIf{Corrections.enabled(this)}?.let{"Der erkannte Text geht zur Korrektur an ${it.company}."}
        return if(audio==null && text==null)"Alles bleibt auf diesem Gerät."
            else listOfNotNull(audio ?: "Deine Aufnahme bleibt auf diesem Gerät.",text).joinToString(" ")
    }
    private fun askMicrophone() {
        if(allowed || (prefs.getBoolean("asked",false) && !shouldShowRequestPermissionRationale(RECORD_AUDIO))) {
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,Uri.parse("package:$packageName")))
        } else {
            prefs.edit().putBoolean("asked",true).apply()
            requestPermissions(arrayOf(RECORD_AUDIO),1)
        }
    }
    private fun signInNotice(r:CloudProvider){
        val text=when(faultOf(r) ?: return){
            "Anmeldung abgelaufen" -> "Die Anmeldung bei ${r.company} ist abgelaufen."
            else -> "Dafür fehlt die Anmeldung bei ${r.company}."
        }
        live.put(ui.notice(text,"Zu den Konten"){open(Page.ACCOUNTS)})
    }
    private fun signInHint()=if(CloudProvider.entries.all{faultOf(it)==null})"" else "Anmelden kannst du dich im Hauptmenü unter „Konten“. "

    // Speech recognition

    private fun speech()=with(ui) {
        account(mode)?.let{signInNotice(it)}
        live.put(card().apply {
            item(radio(SpeechMode.VOSK.name,SpeechMode.VOSK.title,"Offline auf diesem Gerät, nur Deutsch. Kein Konto nötig.",mode==SpeechMode.VOSK){choose(SpeechMode.VOSK)})
            CloudProvider.entries.forEach { r ->
                val detail=lockText(r,"Live-Erkennung in der Cloud, experimentell.")
                item(accountRadio(r,r.mode.name,r.plan,detail,mode==r.mode){choose(r.mode)})
            }
        },if(live.childCount>0)16 else 0)
        if(mode==SpeechMode.MOCK)live.put(note("Der Testmodus ist an. Eine Auswahl hier beendet ihn."),12)
        live.put(note(signInHint()+"Bei einem Fehler wechselt Sona nicht zu einem anderen Anbieter. In der Cloud gilt die Sprache deines Geräts."),12)
    }
    /** Can only be chosen with a usable sign-in. An expired choice stays visible. */
    private fun accountRadio(r:CloudProvider,key:String,title:String,detail:String,on:Boolean,click:()->Unit)=with(ui) {
        enable(radio(key,title,detail,on && state(r).signedIn!=false,8,click),faultOf(r)==null)
    }
    private fun choose(option:SpeechMode) {
        if(mode==option)return
        val text=when(option){
            SpeechMode.ANTHROPIC -> "Nach Start sendet Sona deine Aufnahme zur Transkription an Anthropic. Der Dienst ist experimentell und erfordert eine ausdrückliche Berechtigung. Es erfolgt kein automatischer Wechsel zu einem anderen Anbieter."
            SpeechMode.OPENAI -> "Nach Start sendet Sona deine Aufnahme zur Transkription an OpenAI. Der Zugang nutzt deine ChatGPT-Anmeldung, ist experimentell und von OpenAI für Apps nicht freigegeben. Er kann jederzeit entfallen. Es erfolgt kein automatischer Wechsel zu einem anderen Anbieter."
            else -> {useMode(option);return}
        }
        AlertDialog.Builder(this).setTitle("${option.title} zur Spracherkennung verwenden?").setMessage(text)
            .setNegativeButton("Zurück",null)
            .setPositiveButton("Verwenden"){_,_->useMode(option)}.show()
    }

    // Keyboard

    private fun keyboard()=with(ui) {
        live.put(heading("Darstellung"))
        live.put(card().apply {
            KeyboardLook.entries.forEach { option ->
                item(radio(option.name,option.title,option.detail,look==option){look=option})
            }
        },8)
        live.put(note("Beide haben dieselben Funktionen."),12)
    }

    // Correction

    private fun correction()=with(ui) {
        val c=this@Setup
        val provider=Corrections.provider(c)
        val enabled=Corrections.enabled(c)
        if(enabled)signInNotice(provider)
        live.put(card().apply {
            val block=if(enabled)null else correctionBlock(::faultOf)
            item(enable(switch("enabled","Diktat korrigieren",block ?: "Überarbeitet den Text nach dem Stopp. Auch auf der Tastatur schaltbar.",enabled){
                if(enabled)Corrections.disable(c) else Corrections.enable(c)
            },block==null))
        },if(live.childCount>0)16 else 0)
        live.put(heading("Anweisung"),24)
        live.put(card().apply {
            val current=Corrections.style(c).id
            Corrections.styles(c).forEach { style ->
                val detail=style.text.ifEmpty{Bridge.defaultPrompt()}.replace(Regex("\\s+")," ")
                item(LinearLayout(c).apply {
                    gravity=Gravity.CENTER_VERTICAL
                    addView(radio("style${style.id}",style.name,detail,style.id==current,1){Corrections.useStyle(c,style.id)},Params(0,-2,1f))
                    addView(iconButton("pen","${style.name} bearbeiten"){editing=style.id;open(Page.STYLE)},Params(dp(48),dp(48)).apply{rightMargin=dp(8)})
                })
            }
            item(link("new","plus","Neue Anweisung",""){editing=null;open(Page.STYLE)})
        },8)
        live.put(heading("Modell"),24)
        live.put(card().apply {
            CloudProvider.entries.reversed().forEach{item(modelRow(it,provider==it))}
        },8)
        val target=if(state(provider).signedIn==false)"" else "Der erkannte Text und die Anweisung gehen an ${provider.company}. "
        live.put(note(target+"Bei Fehlern oder nach zehn Sekunden fügt Sona das Original ein. "+signInHint()),12)
    }
    private fun modelRow(r:CloudProvider,on:Boolean):View=with(ui) {
        val model=Corrections.modelName(this@Setup,r)
        val openai=r==CloudProvider.OPENAI
        val ready=faultOf(r)==null
        val title=model.takeIf{state(r).signedIn!=false || !openai} ?: if(ready)"OpenAI-Modell wählen" else "OpenAI-Modell"
        val detail=lockText(r,if(openai)accounts.modelNote.ifEmpty{r.plan} else r.plan)
        fun pick(){if(!accounts.modelBusy)accounts.chooseModel()}
        val row=accountRadio(r,"model${r.name}",title,detail,on){
            if(model==null)pick() else Corrections.choose(this@Setup,r)
        }
        if(!openai || !ready || model==null)return@with row
        LinearLayout(this@Setup).apply {
            gravity=Gravity.CENTER_VERTICAL
            addView(row,Params(0,-2,1f))
            addView(rowAction("Ändern","OpenAI-Modell ändern"){pick()},Params(-2,dp(48)).apply{rightMargin=dp(8)})
        }
    }

    private fun original()=Corrections.styles(this).firstOrNull{it.id==editing}
    private fun styleChanged():Boolean {
        val old=original()
        return name?.text.toString()!=old?.name.orEmpty() ||
            instruction?.text.toString()!=old?.run{text.ifEmpty{Bridge.defaultPrompt()}}.orEmpty()
    }
    private fun styleFields()=with(ui) {
        val old=original()
        val title=field(EditText(this@Setup),"z. B. Stichpunkte").apply {
            // Fixed ids let Android keep the input when the activity is built again.
            id=1
            inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            filters=arrayOf(InputFilter.LengthFilter(24))
            setText(old?.name.orEmpty())
        }
        val body=field(EditText(this@Setup),"z. B. Gliedere den Inhalt in kurze Stichpunkte. Lasse nichts weg und ergänze nichts.").apply {
            id=2
            inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions=EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
            minLines=8
            gravity=Gravity.TOP
            setText(old?.run{text.ifEmpty{Bridge.defaultPrompt()}}.orEmpty())
        }
        name=title
        instruction=body
        fixed.put(heading("Name").apply{labelFor=1})
        fixed.put(title,8)
        fixed.put(heading("Was soll mit dem Text passieren?").apply{labelFor=2},20)
        fixed.put(body,8)
        val save=button("Speichern",true){saveStyle(title,body)}
        fixed.put(when(old?.id){
            null -> buttons(save)
            Corrections.STANDARD -> buttons(save,button("Standardtext",false){body.setText(Bridge.defaultPrompt())})
            else -> buttons(save,button("Löschen",false){deleteStyle(old)})
        },16)
        fixed.put(note("Sona sendet die Anweisung bei jeder Korrektur an den gewählten Anbieter und stellt eine feste Sicherheitsanweisung voran."),16)
    }
    private fun saveStyle(title:EditText,body:EditText) {
        val name=title.text.toString().trim()
        val text=body.text.toString().trim()
        fun reject(field:EditText,why:String){field.error=why;field.requestFocus()}
        when {
            name.isEmpty() -> reject(title,"Bitte einen Namen eingeben")
            Corrections.styles(this).any{it.id!=editing && it.name.equals(name,true)} -> reject(title,"Diesen Namen gibt es schon")
            text.isEmpty() -> reject(body,"Bitte eine Anweisung eingeben")
            else -> {
                Corrections.saveStyle(this,editing,name,text)
                leave()
            }
        }
    }
    private fun deleteStyle(style:CorrectionStyle) {
        val next=if(Corrections.style(this).id==style.id)"Danach gilt wieder „${Corrections.styles(this).first().name}“."
            else "Die Anweisung wird endgültig entfernt."
        AlertDialog.Builder(this).setTitle("„${style.name}“ löschen?").setMessage(next)
            .setNegativeButton("Zurück",null)
            .setPositiveButton("Löschen"){_,_->Corrections.deleteStyle(this,style.id);leave()}.show()
    }

    // Accounts

    private fun accountCards()=with(ui) {
        live.put(note("Einmal anmelden, dann für alle aufgeführten Funktionen nutzbar."))
        CloudProvider.entries.forEach { r ->
            val state=state(r)
            val fault=faultOf(r)
            live.put(card(true).apply {
                addView(label(r.plan,18,strong=true))
                val expired=state.signedIn==true && fault!=null
                addView(note(if(state.pending)"Wartet auf Anmeldung …" else accountState(r),if(expired && !state.pending)warn else muted))
                r.features.forEachIndexed { index,feature ->
                    put(LinearLayout(context).apply {
                        gravity=Gravity.CENTER_VERTICAL
                        addView(icon("check",accent),Params(dp(20),dp(20)).apply{rightMargin=dp(10)})
                        addView(label(feature,15))
                    },if(index==0)12 else 6)
                }
                if(state.note.isNotEmpty())put(note(state.note).apply{setTextIsSelectable(true)},12)
                fun act(title:String,primary:Boolean,click:()->Unit)=enable(button(title,primary,click),!state.busy)
                put(when {
                    state.pending && r==CloudProvider.OPENAI -> buttons(act("Anmeldung abbrechen",false){accounts.cancelOpenAi()})
                    state.pending -> buttons(act("Code eingeben",true){accounts.enterCode()},act("Abbrechen",false){accounts.cancelAnthropic()})
                    expired -> buttons(act("Neu anmelden",true){accounts.signIn(r)})
                    state.signedIn==true -> buttons(act("Abmelden",false){accounts.signOut(r)})
                    else -> buttons(act("Im Browser anmelden",true){accounts.signIn(r)})
                },16)
            },16)
        }
        live.put(note("Zugangsdaten liegen verschlüsselt auf diesem Gerät. Vosk braucht kein Konto."),16)
    }

    // Diagnostics

    private fun diagnostics()=with(ui) {
        fun report(title:String,text:String)=card(true).apply {
            addView(label(title,16,strong=true))
            put(note(text).apply{setTextIsSelectable(true)},8)
        }
        live.put(report("Letztes Diktat",Engine.lastTimes.ifEmpty{"Noch kein Diktat eingefügt."}))
        live.put(report("Letzte Korrektur",Corrections.lastReport.ifEmpty{"Noch keine Korrektur abgeschlossen."}),16)
        live.put(note("Seit dem Start der App. Enthält Zeiten und Status, nie den Text."),12)
        if(mode==SpeechMode.ANTHROPIC){
            live.put(heading("Anthropic-Spracherkennung"),24)
            val on=prefs.getBoolean("diagnostics",false)
            live.put(card().apply {
                item(plain("voice","Verbindung ohne Mikrofon prüfen",accounts.voiceNote.ifEmpty{"Baut nur die Verbindung auf."}){
                    if(!accounts.claude.busy)accounts.checkVoice()
                })
                item(switch("report","Diagnosemodus","Ab dem nächsten Diktat. Nur Nachrichtentypen, Anzahl und Zeiten im Arbeitsspeicher. Ausschalten löscht den Bericht.",on){
                    AnthropicAccount.lastReport=""
                    prefs.edit().putBoolean("diagnostics",!on).apply()
                })
            },8)
            if(on)live.put(report("Letzte Aufnahme",AnthropicAccount.lastReport.ifEmpty{"Noch keine Diagnose. Ein Diktat mit Stopp abschließen."}),16)
        }
        live.put(heading("Für Entwickler"),24)
        live.put(card().apply {
            val on=mode==SpeechMode.MOCK
            item(switch("mock","Testmodus (Mock)","Fügt immer „Hallo von Sona.“ ein, ohne Spracherkennung.",on){useMock(!on)})
        },8)
    }
}
