package de.sona.ime

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import android.os.Bundle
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
    private val accountBody=LinearLayout(host)
    private val voice=LinearLayout(host)
    private val info=host.label("",14,slate)
    private val correction=CheckBox(host)
    private val correctionText=host.label("",15,slate)
    private val revisers=LinearLayout(host)
    private val openai=LinearLayout(host)
    private val openaiBody=LinearLayout(host)
    private val openaiInfo=host.label("",14,slate)
    private var openaiPolling=false
    /** Null until the credential store has been read once. */
    private var openaiSignedIn:Boolean?=null
    private val model=LinearLayout(host)
    private val modelInfo=host.label("",14,slate)
    private val openaiTitle:(String)->Unit
    private val accountTitle:(String)->Unit
    private val openaiLogin=host.action("Mit ChatGPT anmelden",ink,Color.WHITE){
        AlertDialog.Builder(host).setTitle("Mit ChatGPT anmelden?")
            .setMessage("Sona nutzt dein ChatGPT-Abo für die Textkorrektur und, wenn du sie auswählst, für die Spracherkennung, ohne API-Key. Die Anmeldung öffnet sich im Browser. Danach leitet der Browser an Sona auf diesem Gerät zurück (localhost, Port 1455). Sona meldet sich dabei wie die Codex CLI an. Dieser Weg ist für Android-Apps nicht offiziell dokumentiert. Bei Plus teilt sich Sona das Fünf-Stunden-Kontingent mit anderen Apps, die das Abo nutzen.")
            .setNegativeButton("Zurück",null).setPositiveButton("Browser öffnen"){_,_->signInOpenAi()}.show()
    }
    private val openaiModel=host.action("Korrekturmodell wählen",ink,Color.WHITE){chooseModel()}
    private val openaiCancel=host.action("Anmeldung abbrechen",slate,Color.WHITE){
        cancelOpenAi()
    }
    private val openaiLogout=host.action("Von ChatGPT abmelden",0xffe6ece9.toInt(),ink){
        AlertDialog.Builder(host).setTitle("Von ChatGPT abmelden?")
            .setMessage("Sona widerruft den Zugang bei OpenAI und löscht ihn auf diesem Gerät. Spracherkennung und Korrektur mit OpenAI bleiben aus, bis du dich erneut anmeldest. Statt der Spracherkennung mit OpenAI wird Vosk ausgewählt.")
            .setNegativeButton("Zurück",null).setPositiveButton("Abmelden"){_,_->
                if(Corrections.reviser(host)==Reviser.OPENAI)Corrections.disable(host)
                if(host.mode==Mode.OPENAI)select(Mode.VOSK)
                openaiTask {OpenAi.logout(host)}
            }.show()
    }
    private val prefsChanged=android.content.SharedPreferences.OnSharedPreferenceChangeListener { _,key ->
        if(key=="correction" || key=="correctionProvider")post{render()}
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
            .setMessage("Sona löscht den Claude-Zugang auf diesem Gerät, wechselt zu Vosk und schaltet die Korrektur mit Claude aus. Beim Anbieter wird nichts widerrufen.")
            .setNegativeButton("Zurück",null).setPositiveButton("Abmelden"){_,_->
                host.prefs.edit().putString("provider",Mode.VOSK.name).apply()
                if(Corrections.reviser(host)==Reviser.ANTHROPIC)Corrections.disable(host)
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
                } else if(option==Mode.OPENAI && host.mode!=option){
                    AlertDialog.Builder(host).setTitle("OpenAI zur Spracherkennung verwenden?")
                        .setMessage("Nach Start sendet Sona deine Aufnahme zur Transkription an OpenAI. Der Zugang nutzt deine ChatGPT-Anmeldung, ist experimentell und von OpenAI für Apps nicht freigegeben. Er kann jederzeit entfallen. Es erfolgt kein automatischer Wechsel zu einem anderen Anbieter.")
                        .setNegativeButton("Zurück",null)
                        .setPositiveButton("Cloud auswählen"){_,_->select(option)}.show()
                } else select(option)
            }.apply{setPadding(0,0,0,0)}
            choices.addView(button,Params(0,-1,if(option==Mode.CLOUD)1.35f else 1f).apply {
                if(option!=Mode.VOSK)leftMargin=host.dp(5)
            })
        }
        addView(description,Params(-1,-2).apply{topMargin=host.dp(10)})
        addView(host.label("Diktatkorrektur",19).apply{typeface=Typeface.DEFAULT_BOLD},Params(-1,-2).apply{topMargin=host.dp(22)})
        addView(correctionText,Params(-1,-2).apply{topMargin=host.dp(6)})
        addView(revisers,Params(-1,host.dp(50)).apply{topMargin=host.dp(10)})
        Reviser.entries.forEachIndexed { index,option ->
            revisers.addView(host.action(option.title,ink,Color.WHITE){
                Corrections.choose(host,option)
                render()
            },Params(0,-1,1f).apply{if(index>0)leftMargin=host.dp(5)})
        }
        model.orientation=VERTICAL
        modelInfo.setTextIsSelectable(true)
        model.addView(modelInfo)
        model.addView(openaiModel,Params(-1,host.dp(50)).apply{topMargin=host.dp(8)})
        addView(model,Params(-1,-2).apply{topMargin=host.dp(10)})
        correction.setTextColor(ink)
        correction.setOnCheckedChangeListener{_,on->
            if(on==Corrections.enabled(host))return@setOnCheckedChangeListener
            if(on) Corrections.enable(host) else Corrections.disable(host)
        }
        addView(correction,Params(-1,-2).apply{topMargin=host.dp(8)})
        addView(host.action("Korrekturanweisung bearbeiten",slate,Color.WHITE){editPrompt()},
            Params(-1,host.dp(48)).apply{topMargin=host.dp(6)})
        addView(host.action("Letzte Zeiten und Korrekturdiagnose",slate,Color.WHITE){
            AlertDialog.Builder(host).setTitle("Diagnose seit dem Start der App")
                .setMessage("Letztes Diktat\n"+Account.lastTimes.ifEmpty{"Noch kein Diktat eingefügt."}+
                    "\n\nLetzte Korrektur\n"+Corrections.lastReport.ifEmpty{"Noch keine Korrektur abgeschlossen."})
                .setPositiveButton("Schließen",null).show()
        },Params(-1,host.dp(48)).apply{topMargin=host.dp(6)})
        addView(host.label("Konten",19).apply{typeface=Typeface.DEFAULT_BOLD},Params(-1,-2).apply{topMargin=host.dp(22)})
        openaiBody.orientation=VERTICAL
        openaiInfo.setTextIsSelectable(true)
        openaiBody.addView(openaiInfo,Params(-1,-2).apply{topMargin=host.dp(4)})
        listOf(openaiLogin,openaiCancel).forEach {
            openaiBody.addView(it,Params(-1,host.dp(50)).apply{topMargin=host.dp(8)})
        }
        openaiBody.addView(openaiLogout,Params(-1,host.dp(48)).apply{topMargin=host.dp(8)})
        openaiCancel.visibility=View.GONE
        openaiTitle=fold(openai,"foldOpenAi",openaiBody)
        openai.visibility=View.GONE
        addView(openai)
        addView(account)
        accountBody.orientation=VERTICAL
        accountBody.addView(info,Params(-1,-2).apply{topMargin=host.dp(4)})
        listOf(login,paste,cancel).forEach {
            accountBody.addView(it,Params(-1,host.dp(50)).apply{topMargin=host.dp(8)})
        }
        accountBody.addView(edit,Params(-1,host.dp(48)).apply{topMargin=host.dp(10)})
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
        accountBody.addView(voice)
        accountBody.addView(clear,Params(-1,host.dp(48)).apply{topMargin=host.dp(6)})
        accountTitle=fold(account,"foldClaude",accountBody)
        account.visibility=View.GONE
        render()
    }

    /** Puts [body] under a header that folds it. The state is kept per [key]. Returns the title setter. */
    private fun fold(box:LinearLayout,key:String,body:View):(String)->Unit {
        var title=""
        box.orientation=VERTICAL
        val header=host.label("",16).apply{
            typeface=Typeface.DEFAULT_BOLD
            minHeight=host.dp(48)
            isClickable=true
        }
        fun show(open:Boolean){
            body.visibility=if(open)View.VISIBLE else View.GONE
            header.text=(if(open)"▾  " else "▸  ")+title
            header.contentDescription=title+if(open)", ausgeklappt" else ", eingeklappt"
        }
        header.setOnClickListener{
            val open=body.visibility!=View.VISIBLE
            host.prefs.edit().putBoolean(key,!open).apply()
            show(open)
        }
        show(!host.prefs.getBoolean(key,false))
        box.addView(header,Params(-1,-2).apply{topMargin=host.dp(10)})
        box.addView(body)
        return {title=it;show(body.visibility==View.VISIBLE)}
    }

    /** Names what an account is currently needed for. */
    private fun purpose(speech:Boolean,correction:Boolean)=
        " · für "+listOfNotNull("Spracherkennung".takeIf{speech},"Korrektur".takeIf{correction}).joinToString(" und ")

    /** The model belongs to the correction and only matters while OpenAI is selected there. */
    private fun renderModel(){
        model.visibility=if(Corrections.reviser(host)==Reviser.OPENAI)View.VISIBLE else View.GONE
        openaiModel.visibility=if(openaiSignedIn==true)View.VISIBLE else View.GONE
        val name=OpenAi.modelName(host)
        modelInfo.text=when {
            openaiSignedIn==null -> "Anmeldung wird geprüft …"
            openaiSignedIn==false -> "Bitte zuerst unten bei „Konten“ mit ChatGPT anmelden."
            name.isEmpty() -> "Noch kein Korrekturmodell gewählt"
            else -> "Korrekturmodell: $name"
        }
    }

    private fun showSignedIn(signedIn:Boolean){
        openaiSignedIn=signedIn
        openaiLogout.visibility=if(signedIn)View.VISIBLE else View.GONE
        openaiLogin.text=if(signedIn)"Erneut mit ChatGPT anmelden" else "Mit ChatGPT anmelden"
        renderModel()
    }

    private fun select(option:Mode){
        host.prefs.edit().putString("provider",option.name).apply()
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
            Mode.OPENAI -> "Cloud · Deine Aufnahme geht an OpenAI (gpt-live-transcribe). Diktiersprache gemäß Android-Systemsprache. Experimentell, benötigt die Anmeldung bei ChatGPT."
        }
        val reviser=Corrections.reviser(host)
        Reviser.entries.forEachIndexed { index,option ->
            revisers.getChildAt(index).apply {
                isSelected=option==reviser
                background=host.box(if(option==reviser)mint else 0xffdce6e2.toInt())
                (this as Button).setTextColor(ink)
            }
        }
        correctionText.text=when(reviser){
            Reviser.ANTHROPIC -> "Nach dem Stopp formuliert Claude dein Diktat standardmäßig kurz und prägnant im Caveman-Stil. Für die Korrektur werden der erkannte Text und die Korrekturanweisung an Claude gesendet. Standardmäßig aus, auch auf der Tastatur schaltbar. Bei Fehlern oder nach 10 Sekunden fügt Sona das Original ein. Benötigt die Anmeldung bei Claude."
            Reviser.OPENAI -> "Nach dem Stopp formuliert ein OpenAI-Modell dein Diktat standardmäßig kurz und prägnant im Caveman-Stil. Für die Korrektur werden der erkannte Text und die Korrekturanweisung an OpenAI gesendet und über dein ChatGPT-Abo abgerechnet, nie über eine API. Standardmäßig aus, auch auf der Tastatur schaltbar. Bei Fehlern oder nach 10 Sekunden fügt Sona das Original ein."
        }
        correction.text="Korrektur mit "+reviser.title
        val on=Corrections.enabled(host)
        if(correction.isChecked!=on)correction.isChecked=on
        renderModel()
        val showOpenAi=host.chatgpt
        if(showOpenAi)openaiTitle("ChatGPT"+purpose(mode==Mode.OPENAI,reviser==Reviser.OPENAI))
        val openaiShown=openai.visibility==View.VISIBLE
        openai.visibility=if(showOpenAi)View.VISIBLE else View.GONE
        if(showOpenAi && !openaiShown && !openaiPolling)openaiTask {OpenAi.status(host)}
        voice.visibility=if(mode==Mode.CLOUD)View.VISIBLE else View.GONE
        val claude=host.claude
        if(claude)accountTitle("Claude"+purpose(mode==Mode.CLOUD,reviser==Reviser.ANTHROPIC))
        val shown=account.visibility==View.VISIBLE
        if(shown && !claude)Account.worker.execute{Bridge.loginCancel()}
        account.visibility=if(claude)View.VISIBLE else View.GONE
        if(claude && (!shown || mode==Mode.CLOUD))task { Account.status(host) }
    }

    override fun onAttachedToWindow(){super.onAttachedToWindow();host.prefs.registerOnSharedPreferenceChangeListener(prefsChanged)}
    override fun onDetachedFromWindow(){host.prefs.unregisterOnSharedPreferenceChangeListener(prefsChanged);super.onDetachedFromWindow()}

    private fun editPrompt(){
        val standard=Bridge.defaultPrompt()
        val field=EditText(host).apply{
            inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions=EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
            minLines=4
            maxLines=10
            gravity=android.view.Gravity.TOP or android.view.Gravity.START
            setText(Corrections.prompt(host).ifBlank{standard})
            setSelection(0)
        }
        val layout=LinearLayout(host).apply{
            orientation=VERTICAL
            setPadding(host.dp(20),host.dp(8),host.dp(20),0)
            addView(host.label("Lokal gespeichert und bei jeder Korrektur an den gewählten Anbieter gesendet. Leer lassen für den Caveman-Stil. Eine feste Sicherheitsanweisung wird automatisch vorangestellt.",14,slate))
            addView(field,Params(-1,-2))
            addView(host.action("Standard wiederherstellen",slate,Color.WHITE){
                field.setText(standard)
                field.setSelection(0)
            },Params(-1,host.dp(48)))
        }
        AlertDialog.Builder(host).setTitle("Korrekturanweisung")
            .setView(ScrollView(host).apply{addView(layout)})
            .setNegativeButton("Abbrechen",null)
            .setPositiveButton("Speichern"){_,_->Corrections.savePrompt(host,field.text.toString())}
            .show()
    }

    /** Opens the system browser as a Custom Tab where available, without an extra library. */
    private fun browse(uri:Uri){
        val intent=Intent(Intent.ACTION_VIEW,uri).addCategory(Intent.CATEGORY_BROWSABLE)
            .putExtras(Bundle().apply{putBinder("android.support.customtabs.extra.SESSION",null)})
        host.startActivity(intent)
    }

    private fun signInOpenAi(){
        openaiTask {
            val uri=Uri.parse(OpenAi.startLogin(host))
            check(uri.scheme=="https" && uri.authority=="auth.openai.com"){"protocol"}
            host.runOnUiThread {
                if(host.isDestroyed || host.isFinishing){Account.worker.execute{OpenAi.cancelLogin()};return@runOnUiThread}
                try {
                    // Keeps Sona reachable on localhost:1455 while the browser is in front.
                    SignInService.start(host)
                    browse(uri)
                    openaiPolling=true
                    openaiCancel.visibility=View.VISIBLE
                    openaiLogin.visibility=View.GONE
                    pollOpenAi()
                } catch(_:RuntimeException){
                    SignInService.stop(host)
                    openaiTask {OpenAi.cancelLogin();"Browser konnte nicht geöffnet werden."}
                }
            }
            "Im Browser mit ChatGPT anmelden. Sona wartet bis zu fünf Minuten."
        }
    }

    /** Short polls on the shared worker, so the keyboard is never blocked by the sign-in. */
    private fun pollOpenAi(){
        if(!openaiPolling)return
        Account.worker.execute {
            val done=try{if(OpenAi.pollLogin(host))OpenAi.status(host) else null}
                catch(e:Exception){"Anmeldung fehlgeschlagen. "+openaiMessage(e)+openaiDetail()}
            val signedIn=done!=null && OpenAi.signedIn(host)
            host.runOnUiThread {
                if(host.isDestroyed){
                    SignInService.stop(host.applicationContext)
                    Account.worker.execute{OpenAi.cancelLogin()}
                    return@runOnUiThread
                }
                if(!openaiPolling)return@runOnUiThread
                if(done==null){openai.postDelayed({pollOpenAi()},500);return@runOnUiThread}
                openaiPolling=false
                SignInService.stop(host)
                openaiCancel.visibility=View.GONE
                openaiLogin.visibility=View.VISIBLE
                openaiInfo.text=done
                showSignedIn(signedIn)
                if(signedIn && Corrections.reviser(host)==Reviser.OPENAI && OpenAi.model(host).isEmpty())chooseModel()
            }
        }
    }

    private fun chooseModel(){
        modelInfo.text="Modelle werden geladen …"
        openaiModel.isEnabled=false
        Account.worker.execute {
            val models=try{OpenAi.models(host)}catch(e:Exception){
                val text="Angemeldet, aber die Modellliste konnte nicht geladen werden. "+openaiMessage(e)+openaiDetail()
                host.runOnUiThread{if(!host.isDestroyed){openaiModel.isEnabled=true;modelInfo.text=text}}
                return@execute
            }catch(_:LinkageError){emptyList()}
            host.runOnUiThread {
                if(host.isDestroyed)return@runOnUiThread
                openaiModel.isEnabled=true
                if(models.isEmpty()){modelInfo.text="Das Abo bietet Sona derzeit kein Modell an.";return@runOnUiThread}
                AlertDialog.Builder(host).setTitle("OpenAI-Modell")
                    .setItems(models.map{
                        if(it.slug==OpenAi.RECOMMENDED)it.name+" · empfohlen" else it.name
                    }.toTypedArray()){_,which->
                        OpenAi.selectModel(host,models[which])
                    }
                    .setNegativeButton("Abbrechen",null)
                    .setOnDismissListener{renderModel()}
                    .show()
            }
        }
    }

    /** Worker thread. Step, HTTP status and error code of the last failure, if any. */
    private fun openaiDetail():String {
        val detail=try{Bridge.openaiReport()}catch(_:Exception){""}catch(_:LinkageError){""}
        return if(detail.isEmpty()) "" else "\nDetails: $detail"
    }

    private fun openaiMessage(e:Exception)=when(e.message){
        "login","missing or invalid authorization"->"Nicht angemeldet oder Zugang abgelehnt. Bitte mit ChatGPT anmelden."
        "server refused the request (HTTP 403)"->"ChatGPT erlaubt Sona die Nutzung des Abos nicht. Es wurde nichts gespeichert."
        "stored login and legacy file differ, migration stopped"->"Anderes ChatGPT-Konto. Zum Wechseln zuerst abmelden."
        "operation timed out"->"Keine Antwort innerhalb der Wartezeit."
        "session cancelled"->"Anmeldung abgebrochen."
        "transport failed"->"Verbindung fehlgeschlagen."
        "server refused the request (HTTP 429)"->"Kontingent des Abos aufgebraucht. Später erneut versuchen."
        else->"Anmeldung oder Schlüsselspeicher prüfen."
    }

    private fun showSignIn(){
        openaiCancel.visibility=View.GONE
        openaiLogin.visibility=View.VISIBLE
    }

    private fun cancelOpenAi(){
        openaiPolling=false
        SignInService.stop(host)
        showSignIn()
        openaiTask {OpenAi.cancelLogin();"Anmeldung abgebrochen. "+OpenAi.status(host)}
    }

    private fun openaiTask(block:()->String){
        listOf(openaiLogin,openaiModel,openaiLogout).forEach{it.isEnabled=false}
        openaiInfo.text="Bitte warten …"
        Account.worker.execute {
            val result=try{block()}catch(e:Exception){openaiMessage(e)}catch(_:LinkageError){"Native Bibliothek fehlt"}
            val signedIn=OpenAi.signedIn(host)
            host.runOnUiThread {
                if(host.isDestroyed)return@runOnUiThread
                listOf(openaiLogin,openaiModel,openaiLogout).forEach{it.isEnabled=true}
                showSignedIn(signedIn)
                // Without a running sign-in, offer sign-in again instead of cancel.
                if(!openaiPolling)showSignIn()
                openaiInfo.text=result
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
