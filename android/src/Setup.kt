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
internal const val slate = 0xff30494d.toInt()
internal const val soft = 0xffb9cbc8.toInt()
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
        START("Sona"), SPEECH("Spracherkennung"), CORRECTION("Korrektur"), STYLE("Anweisung"), KEYBOARD("Tastatur"),
        ACCOUNTS("Konten"), DIAGNOSTICS("Diagnose")
    }
    private val ui by lazy{Ui(this)}
    private lateinit var accounts:Accounts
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
        accounts=Accounts(this){render()}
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

    /** Order of the accounts on every page. */
    private val both=listOf(Reviser.OPENAI,Reviser.ANTHROPIC)
    private fun usedForSpeech(r:Reviser)=mode==if(r==Reviser.OPENAI)Mode.OPENAI else Mode.CLOUD
    private fun usedForCorrection(r:Reviser)=Corrections.enabled(this) && Corrections.reviser(this)==r
    private fun state(r:Reviser)=if(r==Reviser.OPENAI)accounts.openai else accounts.claude
    private fun account(r:Reviser)=if(r==Reviser.OPENAI)"ChatGPT" else "Claude"
    private fun company(r:Reviser)=if(r==Reviser.OPENAI)"OpenAI" else "Anthropic"
    private fun missing(r:Reviser)=state(r).signedIn==false && (usedForSpeech(r) || usedForCorrection(r))
    private fun modelMissing()=usedForCorrection(Reviser.OPENAI) && !missing(Reviser.OPENAI) && OpenAi.model(this).isEmpty()

    private fun start() {
        val gone=both.filter{missing(it)}.joinToString(" und "){account(it)}
        val installed=allowed && active && selected
        val problem=when {
            allowed && active && !selected -> "Gerade ist eine andere Tastatur ausgewählt."
            !installed -> "Die Tastatur ist noch nicht eingerichtet."
            gone.isNotEmpty() -> "Anmeldung fehlt: $gone"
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
        val signedIn=both.filter{state(it).signedIn==true}.joinToString(" und "){account(it)}
        with(ui) {
            live.put(card().apply {
                item(link("speech","mic","Spracherkennung",if(mode==Mode.MOCK)"Mock · Testmodus" else mode.title){open(Page.SPEECH)})
                item(link("correction","pen","Korrektur",if(Corrections.enabled(this@Setup))Corrections.style(this@Setup).name+" · "+corrector() else "Aus",modelMissing()){open(Page.CORRECTION)})
                item(link("keyboard","keyboard","Tastatur",look.title){open(Page.KEYBOARD)})
                item(link("accounts","user","Konten",when {
                    gone.isNotEmpty() -> "$gone: Anmeldung fehlt"
                    Reviser.entries.any{state(it).signedIn==null} -> "Wird geprüft …"
                    signedIn.isEmpty() -> "Kein Konto angemeldet"
                    else -> "$signedIn angemeldet"
                },gone.isNotEmpty()){open(Page.ACCOUNTS)})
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
    private fun corrector()=when {
        Corrections.reviser(this)==Reviser.ANTHROPIC -> Reviser.ANTHROPIC.title
        OpenAi.model(this).isEmpty() -> "OpenAI, Modell fehlt"
        else -> "OpenAI, "+OpenAi.modelName(this)
    }
    private fun privacy():String {
        val audio=Reviser.entries.firstOrNull{usedForSpeech(it)}?.let{"Deine Aufnahme geht an ${company(it)}."}
        val text=Reviser.entries.firstOrNull{usedForCorrection(it)}?.let{"Der erkannte Text geht zur Korrektur an ${company(it)}."}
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
    private fun signInNotice(r:Reviser){
        live.put(ui.notice("Dafür fehlt die Anmeldung bei ${account(r)}.","Zu den Konten"){open(Page.ACCOUNTS)})
    }

    // Speech recognition

    private fun speech()=with(ui) {
        Reviser.entries.firstOrNull{usedForSpeech(it) && missing(it)}?.let{signInNotice(it)}
        live.put(card().apply {
            listOf(Mode.VOSK to "Offline auf diesem Gerät, nur Deutsch. Kein Konto nötig.",
                Mode.OPENAI to "Live-Erkennung in der Cloud, experimentell. Nutzt dein ChatGPT-Konto.",
                Mode.CLOUD to "Live-Erkennung in der Cloud, experimentell. Nur für freigegebene Claude-Zugänge, ein Abo allein genügt nicht."
            ).forEach { (option,detail) ->
                item(radio(option.name,option.title,detail,mode==option){choose(option)})
            }
        },if(live.childCount>0)16 else 0)
        if(mode==Mode.MOCK)live.put(note("Der Testmodus ist an. Eine Auswahl hier beendet ihn."),12)
        live.put(note("Bei einem Fehler wechselt Sona nicht zu einem anderen Anbieter. In der Cloud gilt die Sprache deines Geräts."),12)
    }
    private fun choose(option:Mode) {
        if(mode==option)return
        val text=when(option){
            Mode.CLOUD -> "Nach Start sendet Sona deine Aufnahme zur Transkription an Anthropic. Der Dienst ist experimentell und erfordert eine ausdrückliche Berechtigung. Es erfolgt kein automatischer Wechsel zu einem anderen Anbieter."
            Mode.OPENAI -> "Nach Start sendet Sona deine Aufnahme zur Transkription an OpenAI. Der Zugang nutzt deine ChatGPT-Anmeldung, ist experimentell und von OpenAI für Apps nicht freigegeben. Er kann jederzeit entfallen. Es erfolgt kein automatischer Wechsel zu einem anderen Anbieter."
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
            Look.entries.forEach { option ->
                item(radio(option.name,option.title,option.detail,look==option){look=option})
            }
        },8)
        live.put(note("Beide haben dieselben Funktionen."),12)
    }

    // Correction

    private fun correction()=with(ui) {
        val c=this@Setup
        val reviser=Corrections.reviser(c)
        if(usedForCorrection(reviser) && missing(reviser))signInNotice(reviser)
        live.put(card().apply {
            val on=Corrections.enabled(c)
            item(switch("enabled","Diktat korrigieren","Überarbeitet den Text nach dem Stopp. Auch auf der Tastatur schaltbar.",on){
                if(on)Corrections.disable(c) else Corrections.enable(c)
            })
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
            item(radio("claude",Reviser.ANTHROPIC.title,"Über dein Claude-Konto",reviser==Reviser.ANTHROPIC){Corrections.choose(c,Reviser.ANTHROPIC)})
            item(radio("openai",Reviser.OPENAI.title,"Über dein ChatGPT-Abo, nie über eine API abgerechnet",reviser==Reviser.OPENAI){Corrections.choose(c,Reviser.OPENAI)})
        },8)
        if(reviser==Reviser.OPENAI && accounts.openai.signedIn==true)live.put(card().apply {
            val detail=accounts.modelNote.ifEmpty{OpenAi.modelName(c).ifEmpty{"Noch kein Modell gewählt"}}
            item(plain("model","OpenAI-Modell",detail){if(!accounts.modelBusy)accounts.chooseModel()})
        },12)
        live.put(note("Der erkannte Text und die Anweisung gehen an ${company(reviser)}. Bei Fehlern oder nach zehn Sekunden fügt Sona das Original ein."),12)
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
    private fun deleteStyle(style:Style) {
        val next=if(Corrections.style(this).id==style.id)"Danach gilt wieder „${Corrections.styles(this).first().name}“."
            else "Die Anweisung wird endgültig entfernt."
        AlertDialog.Builder(this).setTitle("„${style.name}“ löschen?").setMessage(next)
            .setNegativeButton("Zurück",null)
            .setPositiveButton("Löschen"){_,_->Corrections.deleteStyle(this,style.id);leave()}.show()
    }

    // Accounts

    private fun accountCards()=with(ui) {
        live.put(note("Einmal anmelden, dann für Spracherkennung und Korrektur nutzbar."))
        both.forEach { r ->
            val state=state(r)
            val openai=r==Reviser.OPENAI
            val uses=listOfNotNull("Spracherkennung".takeIf{usedForSpeech(r)},"Korrektur".takeIf{usedForCorrection(r)})
            live.put(card(true).apply {
                addView(LinearLayout(context).apply {
                    addView(LinearLayout(context).apply {
                        orientation=LinearLayout.VERTICAL
                        addView(label(account(r),18,strong=true))
                        addView(note(if(uses.isEmpty())"Derzeit nicht verwendet" else "Für "+uses.joinToString(" und ")))
                    },Params(0,-2,1f))
                    addView(label(when {
                        state.pending -> "Wartet …"
                        state.signedIn==null -> "Wird geprüft …"
                        state.signedIn==true -> "Angemeldet"
                        else -> "Nicht angemeldet"
                    },14,when {
                        state.signedIn==true -> accent
                        missing(r) -> warn
                        else -> muted
                    },true))
                })
                if(state.note.isNotEmpty())put(note(state.note).apply{setTextIsSelectable(true)},12)
                fun act(title:String,primary:Boolean,click:()->Unit)=enable(button(title,primary,click),!state.busy)
                val signIn={if(openai)accounts.signInOpenAi() else accounts.signInClaude()}
                put(when {
                    state.pending && openai -> buttons(act("Anmeldung abbrechen",false){accounts.cancelOpenAi()})
                    state.pending -> buttons(act("Code eingeben",true){accounts.enterCode()},act("Abbrechen",false){accounts.cancelClaude()})
                    state.signedIn==true -> buttons(act("Abmelden",false){accounts.signOut(r)},act("Neu anmelden",false,signIn))
                    else -> buttons(act("Im Browser anmelden",uses.isNotEmpty(),signIn))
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
        live.put(report("Letztes Diktat",Account.lastTimes.ifEmpty{"Noch kein Diktat eingefügt."}))
        live.put(report("Letzte Korrektur",Corrections.lastReport.ifEmpty{"Noch keine Korrektur abgeschlossen."}),16)
        live.put(note("Seit dem Start der App. Enthält Zeiten und Status, nie den Text."),12)
        if(mode==Mode.CLOUD){
            live.put(heading("Anthropic Voice"),24)
            val on=prefs.getBoolean("diagnostics",false)
            live.put(card().apply {
                item(plain("voice","Voice ohne Mikrofon prüfen",accounts.voiceNote.ifEmpty{"Baut nur die Verbindung auf."}){
                    if(!accounts.claude.busy)accounts.checkVoice()
                })
                item(switch("report","Diagnosemodus","Ab dem nächsten Diktat. Nur Nachrichtentypen, Anzahl und Zeiten im Arbeitsspeicher. Ausschalten löscht den Bericht.",on){
                    Account.lastReport=""
                    prefs.edit().putBoolean("diagnostics",!on).apply()
                })
            },8)
            if(on)live.put(report("Letzte Aufnahme",Account.lastReport.ifEmpty{"Noch keine Diagnose. Ein Diktat mit Stopp abschließen."}),16)
        }
        live.put(heading("Für Entwickler"),24)
        live.put(card().apply {
            val on=mode==Mode.MOCK
            item(switch("mock","Testmodus (Mock)","Fügt immer „Hallo von Sona.“ ein, ohne Spracherkennung.",on){useMock(!on)})
        },8)
    }
}
