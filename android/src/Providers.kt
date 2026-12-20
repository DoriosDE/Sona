package de.sona.ime

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import android.graphics.Color
import android.graphics.Typeface
import android.text.InputType
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.*

internal class Providers(private val host:Activity):LinearLayout(host) {
    private val choices=LinearLayout(host)
    private val description=host.label("",15,slate)
    private val account=LinearLayout(host)
    private val voice=LinearLayout(host)
    private val info=host.label("",14,slate)
    private val correction=CheckBox(host)
    private val chosen=host.label("",14,slate)
    private val model=host.action("Modell wählen",slate,Color.WHITE){chooseModel(false)}
    private val prefsChanged=android.content.SharedPreferences.OnSharedPreferenceChangeListener { _,key ->
        if(key=="correction" || key=="correctionModel")post{render()}
    }
    private val login=host.action("Bei Claude anmelden",ink,Color.WHITE){
        AlertDialog.Builder(host).setTitle("Bei Claude anmelden?")
            .setMessage("Dieser experimentelle Login nutzt die öffentliche Client-ID von Claude Code. Auch wenn im Browser Claude Code steht, erhält Sona die Tokens und ersetzt bei Erfolg den bisherigen Zugang. Anthropic schließt diesen Login für Drittanbieter-Apps aus. Nur mit ausdrücklicher Genehmigung verwenden.")
            .setNegativeButton("Zurück",null).setPositiveButton("Browser öffnen"){_,_->
                task {
                    val uri=Uri.parse(Bridge.loginStart())
                    check(uri.scheme=="https" && uri.authority=="claude.ai")
                    host.runOnUiThread {
                        if(!host.isDestroyed && !host.isFinishing && host.claude){
                            try {host.startActivity(Intent(Intent.ACTION_VIEW,uri).addCategory(Intent.CATEGORY_BROWSABLE))}
                            catch(_:RuntimeException){task {Bridge.loginCancel();"Browser konnte nicht geöffnet werden."}}
                        }
                    }
                    "Bei Claude anmelden, den vollständigen Code kopieren und hier eingeben."
                }
            }.show()
    }
    private val paste=host.action("Autorisierungscode eingeben",ink,Color.WHITE){enter(false,true)}
    private val cancel=host.action("Anmeldung abbrechen",slate,Color.WHITE){
        task {Bridge.loginCancel();Account.status(host)}
    }
    private val edit=host.action("Token manuell einrichten",slate,Color.WHITE){credentials()}
    private val verify=host.action("Voice ohne Mikrofon prüfen",slate,Color.WHITE){
        task {
            Account.restore(host)
            check(host.mode==Mode.CLOUD){"cancelled"}
            val language=Bridge.cloudStart(false,host.systemLanguageTag())
            try {
                while(Bridge.ready().isEmpty()){
                    check(host.mode==Mode.CLOUD && !host.isDestroyed){"cancelled"}
                    Thread.sleep(25)
                }
                "Voice verbunden · language=$language · "+Account.status(host)
            } finally {Bridge.end(false)}
        }
    }
    private val clear=host.action("Lokal abmelden",0xffe6ece9.toInt(),ink){
        AlertDialog.Builder(host).setTitle("Lokal abmelden?")
            .setMessage("Sona löscht den Zugang auf diesem Gerät, wechselt zu Vosk und schaltet die Korrektur aus. Beim Anbieter wird nichts widerrufen.")
            .setNegativeButton("Zurück",null).setPositiveButton("Abmelden"){_,_->
                host.prefs.edit().putString("provider",Mode.VOSK.name).apply()
                Corrections.disable(host)
                task { Account.logout(host); "Lokal abgemeldet" }
            }.show()
    }

    init {
        orientation=VERTICAL
        addView(host.label("Spracherkennung",19).apply{typeface=Typeface.DEFAULT_BOLD})
        addView(choices,Params(-1,host.dp(50)).apply{topMargin=host.dp(10)})
        Mode.entries.forEach { option ->
            val button=host.action(option.title,ink,Color.WHITE) {
                if(option==Mode.CLOUD && host.mode!=option){
                    AlertDialog.Builder(host).setTitle("Anthropic Voice verwenden?")
                        .setMessage("Nach Start sendet Sona deine Aufnahme zur Transkription an Anthropic. Der Dienst ist experimentell und erfordert eine ausdrückliche Berechtigung. Es erfolgt kein automatischer Wechsel zu einem anderen Anbieter.")
                        .setNegativeButton("Zurück",null)
                        .setPositiveButton("Cloud auswählen"){_,_->select(option)}.show()
                } else select(option)
            }
            choices.addView(button,Params(0,-1,if(option==Mode.CLOUD)1.45f else 1f).apply {
                if(option==Mode.CLOUD)setMargins(host.dp(5),0,host.dp(5),0)
            })
        }
        addView(description,Params(-1,-2).apply{topMargin=host.dp(10)})
        addView(host.label("Diktatkorrektur",19).apply{typeface=Typeface.DEFAULT_BOLD},Params(-1,-2).apply{topMargin=host.dp(22)})
        addView(host.label("Nach Stopp bereinigt Claude Rechtschreibung, Zeichensetzung, Füllwörter und eindeutige Selbstkorrekturen. Übertragen wird nur der erkannte Text, kein Audio. Standardmäßig aus, auch auf der Tastatur schaltbar. Bei Fehlern oder nach 10 Sekunden fügt Sona das Original ein. Benötigt die Anmeldung bei Claude.",15,slate),Params(-1,-2).apply{topMargin=host.dp(6)})
        correction.text="Korrektur mit Claude"
        correction.setTextColor(ink)
        correction.setOnCheckedChangeListener{_,on->
            if(on==Corrections.enabled(host))return@setOnCheckedChangeListener
            when {
                !on -> Corrections.disable(host)
                Corrections.model(host)!=null -> Corrections.enable(host)
                else -> chooseModel(true)
            }
        }
        addView(correction,Params(-1,-2).apply{topMargin=host.dp(8)})
        addView(chosen,Params(-1,-2))
        addView(model,Params(-1,host.dp(48)).apply{topMargin=host.dp(6)})
        addView(host.action("Letzte Korrekturmeldung",slate,Color.WHITE){
            AlertDialog.Builder(host).setTitle("Korrektur · letzter Fehler")
                .setMessage(Corrections.lastProblem.ifEmpty{"Seit dem Start der App ist keine Korrektur fehlgeschlagen."})
                .setPositiveButton("Schließen",null).show()
        },Params(-1,host.dp(48)).apply{topMargin=host.dp(6)})
        account.orientation=VERTICAL
        account.addView(info,Params(-1,-2).apply{topMargin=host.dp(10)})
        listOf(login,paste,cancel).forEach {
            account.addView(it,Params(-1,host.dp(50)).apply{topMargin=host.dp(8)})
        }
        account.addView(edit,Params(-1,host.dp(48)).apply{topMargin=host.dp(10)})
        voice.orientation=VERTICAL
        voice.addView(verify,Params(-1,host.dp(48)).apply{topMargin=host.dp(6)})
        val report=host.action("Letzte Diagnose anzeigen",slate,Color.WHITE){
            AlertDialog.Builder(host).setTitle("Anthropic · letzte Aufnahme")
                .setMessage(Account.lastReport.ifEmpty{"Noch keine Diagnose. Ein Diktat mit Stopp abschließen."})
                .setPositiveButton("Schließen",null).show()
        }
        voice.addView(CheckBox(host).apply{
            text="Diagnosemodus für Anthropic"
            setTextColor(ink)
            isChecked=host.prefs.getBoolean("diagnostics",false)
            report.visibility=if(isChecked)View.VISIBLE else View.GONE
            setOnCheckedChangeListener{_,enabled->
                host.prefs.edit().putBoolean("diagnostics",enabled).apply()
                Account.lastReport=""
                report.visibility=if(enabled)View.VISIBLE else View.GONE
            }
        })
        voice.addView(host.label("Ab dem nächsten Diktat. Nur Nachrichtentypen, Anzahl und Zeiten im Arbeitsspeicher. Ausschalten löscht den Bericht.",13,slate))
        voice.addView(report,Params(-1,host.dp(50)).apply{topMargin=host.dp(6)})
        account.addView(voice)
        account.addView(clear,Params(-1,host.dp(48)).apply{topMargin=host.dp(6)})
        account.visibility=View.GONE
        addView(account)
        render()
    }

    private fun select(option:Mode){
        host.prefs.edit().putString("provider",option.name).apply()
        if(!host.claude)Account.worker.execute{Bridge.loginCancel()}
        render()
    }

    private fun render(){
        val mode=host.mode
        Mode.entries.forEachIndexed { index,option ->
            val selected=option==mode
            choices.getChildAt(index).apply {
                isSelected=selected
                background=host.box(if(selected)mint else 0xffdce6e2.toInt())
                (this as Button).setTextColor(ink)
            }
        }
        description.text=when(mode){
            Mode.VOSK -> "Deutsch · Offline auf diesem Gerät. Audio wird lokal verarbeitet."
            Mode.MOCK -> "Lokaler Mikrofontest mit dem festen Ergebnis „Hallo von Sona.“"
            Mode.CLOUD -> "Cloud · Deine Aufnahme geht an Anthropic. Diktiersprache gemäß Android-Systemsprache, bei fehlender Unterstützung Englisch. Die Vorschau kommt direkt vom Server (Deepgram Nova 3 angefordert). Nur für freigegebene Voice-Zugänge. Ein API-Key oder Abo allein genügt nicht."
        }
        val on=Corrections.enabled(host)
        if(correction.isChecked!=on)correction.isChecked=on
        chosen.text=Corrections.model(host)?.let{"Modell: ${it.name}"} ?: "Noch kein Modell gewählt"
        model.text=if(Corrections.model(host)==null)"Modell wählen" else "Modell ändern"
        voice.visibility=if(mode==Mode.CLOUD)View.VISIBLE else View.GONE
        val claude=host.claude
        val shown=account.visibility==View.VISIBLE
        account.visibility=if(claude)View.VISIBLE else View.GONE
        if(claude && (!shown || mode==Mode.CLOUD))task { Account.status(host) }
    }

    override fun onAttachedToWindow(){super.onAttachedToWindow();host.prefs.registerOnSharedPreferenceChangeListener(prefsChanged)}
    override fun onDetachedFromWindow(){host.prefs.unregisterOnSharedPreferenceChangeListener(prefsChanged);super.onDetachedFromWindow()}

    /** No preselection. Without network the last stored list is offered. */
    private fun chooseModel(enabling:Boolean){
        model.isEnabled=false
        chosen.text="Modelle werden geladen …"
        Account.worker.execute {
            val (models,note)=try {
                Corrections.refresh(host) to null
            } catch(e:Exception){
                Corrections.cached(host) to Corrections.problem(e.message)
            } catch(_:LinkageError){
                Corrections.cached(host) to "Native Bibliothek fehlt"
            }
            host.runOnUiThread {
                if(host.isDestroyed)return@runOnUiThread
                model.isEnabled=true
                fun keepOff(){if(enabling)Corrections.disable(host);render()}
                if(models.isEmpty()){
                    AlertDialog.Builder(host).setTitle("Keine Modelle verfügbar")
                        .setMessage((note ?: "Die Anmeldung meldet keine nutzbaren Modelle.")+" Die Korrektur bleibt aus.")
                        .setPositiveButton("Schließen",null).setOnDismissListener{keepOff()}.show()
                    return@runOnUiThread
                }
                var picked=false
                AlertDialog.Builder(host).setTitle(if(note==null)"Modell für die Korrektur" else "Modell · gespeicherte Liste")
                    .setItems(models.map{it.name}.toTypedArray()){_,which->
                        picked=true
                        Corrections.choose(host,models[which],enable=enabling)
                    }
                    .setNegativeButton("Abbrechen",null)
                    .setOnDismissListener{if(!picked)keepOff() else render()}
                    .show()
            }
        }
    }

    private fun task(block:()->String){
        listOf(login,paste,cancel).forEach{it.isEnabled=false}
        verify.isEnabled=false
        edit.isEnabled=false
        clear.isEnabled=false
        info.text="Bitte warten …"
        Account.worker.execute {
            val result=try{block()}catch(e:Exception){
                when(e.message){
                    "expired"->"Anmeldung abgelaufen. Bitte erneut bei Claude anmelden."
                    "cancelled"->"Prüfung abgebrochen"
                    "login","missing or invalid authorization"->"Zugang fehlt oder wurde abgelehnt."
                    "transport failed","operation timed out"->"Verbindung fehlgeschlagen."
                    "server refused the request (HTTP 403)"->"Kein Zugriff auf Anthropic Voice."
                    "server refused the request (HTTP 429)"->"Limit erreicht. Später erneut versuchen."
                    "logout"->"Vor einem temporären Zugang zuerst lokal abmelden."
                    else ->"Zugang oder Schlüsselspeicher prüfen."
                }
            }catch(_:LinkageError){"Native Bibliothek fehlt"}
            val pending=try{Bridge.loginClient().isNotEmpty()}catch(_:Exception){false}catch(_:LinkageError){false}
            host.runOnUiThread {
                if(!host.isDestroyed){
                    login.visibility=if(pending)View.GONE else View.VISIBLE
                    listOf(paste,cancel).forEach{it.visibility=if(pending)View.VISIBLE else View.GONE}
                    listOf(login,paste,cancel).forEach{it.isEnabled=true}
                    info.text=result
                    verify.isEnabled=true
                    edit.isEnabled=true
                    clear.isEnabled=true
                    if(!host.claude){
                        render()
                        Toast.makeText(host,result,Toast.LENGTH_LONG).show()
                    }
                }
            }
        }
    }

    private fun credentials(){
        AlertDialog.Builder(host).setTitle("Autorisierter Voice-Zugang")
            .setItems(arrayOf("Access-Token · nur Arbeitsspeicher","OAuth · mit Token-Erneuerung")){_,which->
                enter(which==1)
            }.setNegativeButton("Zurück",null).show()
    }

    private fun enter(renew:Boolean,browser:Boolean=false){
        val fields=LinearLayout(host).apply {
            orientation=VERTICAL
            setPadding(host.dp(20),host.dp(6),host.dp(20),0)
            importantForAutofill=View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
        }
        fun field(title:String)=EditText(host).apply {
            hint=title
            isSaveEnabled=false
            inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions=EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            setSingleLine()
        }
        val client=field("Autorisierte Client-ID")
        val secret=field(if(browser)"Code oder Code#state" else if(renew)"Refresh-Token" else "Voice-Access-Token")
        if(renew)fields.addView(client)
        fields.addView(secret)
        val dialog=AlertDialog.Builder(host).setTitle(if(browser)"Autorisierungscode" else if(renew)"OAuth-Zugang" else "Temporärer Zugang")
            .setMessage(if(browser)"Den vollständigen Code von Claude einfügen. Nur für diese Anmeldung gültig. Nach 10 Minuten oder einem Prozessneustart bitte neu anmelden." else if(renew)"Nur einen für Sona freigegebenen, separaten Zugang verwenden. Er wird verschlüsselt gespeichert und ersetzt die bisherige Anmeldung. Keine Tokens anderer Apps übernehmen." else "Ohne „Bearer“ eingeben. Gültig bis zum Ablauf, zur Abmeldung oder zum Ende des App-Prozesses.")
            .setView(fields).setNegativeButton("Abbrechen",null)
            .setPositiveButton("Übernehmen",null).create()
        dialog.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        dialog.setOnDismissListener {client.text.clear();secret.text.clear()}
        dialog.show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val id=client.text.toString().trim()
            if(renew && (id.isEmpty() || id.length>1024 || id.any{it.code !in 33..126})){
                client.error="Client-ID prüfen"
                return@setOnClickListener
            }
            val chars=secret.text
            if(chars.isEmpty() || chars.length>(if(browser)16428 else 16384) || chars.any{it.code !in 33..126} || chars.startsWith("sk-ant-api")){
                secret.error=if(browser)"Vollständigen Code ohne Leerzeichen einfügen" else "Voice-Token ohne Leerzeichen erforderlich"
                return@setOnClickListener
            }
            val bytes=ByteArray(chars.length){chars[it].code.toByte()}
            chars.clear()
            dialog.dismiss()
            task {
                try {
                    if(browser)Account.complete(host,bytes) else Account.install(host,id,bytes)
                    Account.status(host)
                } catch(e:Exception){
                    if(browser && e.message=="missing or invalid authorization")
                        "Code ungültig oder abgelehnt. Bitte erneut bei Claude anmelden."
                    else throw e
                }
                finally {bytes.fill(0)}
            }
        }
    }
}

private typealias Params = LinearLayout.LayoutParams
