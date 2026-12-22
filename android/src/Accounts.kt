package de.sona.ime

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.*

/** Sign-in and sign-out for both accounts. Holds the state that the setup pages show. Main thread only. */
internal class Accounts(private val host:Activity,private val changed:()->Unit) {
    class State {
        /** Null until the credential store has been read once. */
        var signedIn:Boolean?=null
        var note=""
        var busy=false
        /** A sign-in in the browser is running. */
        var pending=false
    }
    val openai=State()
    val claude=State()
    /** Progress or error of the model list. Empty shows the chosen model. */
    var modelNote=""
        private set
    var modelBusy=false
        private set
    var voiceNote=""
        private set
    private val main=Handler(Looper.getMainLooper())

    fun load(){
        openaiTask {""}
        claudeTask {claudeNote()}
    }

    fun signInOpenAi(){
        AlertDialog.Builder(host).setTitle("Mit ChatGPT anmelden?")
            .setMessage("Sona nutzt dein ChatGPT-Abo für die Textkorrektur und, wenn du sie auswählst, für die Spracherkennung, ohne API-Key. Die Anmeldung öffnet sich im Browser. Danach leitet der Browser an Sona auf diesem Gerät zurück (localhost, Port 1455). Sona meldet sich dabei wie die Codex CLI an. Dieser Weg ist für Android-Apps nicht offiziell dokumentiert. Bei Plus teilt sich Sona das Fünf-Stunden-Kontingent mit anderen Apps, die das Abo nutzen.")
            .setNegativeButton("Zurück",null).setPositiveButton("Browser öffnen"){_,_->startOpenAi()}.show()
    }

    fun signInClaude(){
        AlertDialog.Builder(host).setTitle("Bei Claude anmelden?")
            .setMessage("Dieser experimentelle Login nutzt die öffentliche Client-ID von Claude Code. Auch wenn im Browser Claude Code steht, erhält Sona die Tokens und ersetzt bei Erfolg den bisherigen Zugang. Anthropic schließt diesen Login für Drittanbieter-Apps aus. Nur mit ausdrücklicher Genehmigung verwenden.")
            .setNegativeButton("Zurück",null).setPositiveButton("Browser öffnen"){_,_->
                claudeTask {
                    val uri=Uri.parse(Bridge.loginStart())
                    check(uri.scheme=="https" && uri.authority=="claude.ai")
                    host.runOnUiThread {
                        if(!host.isDestroyed && !host.isFinishing){
                            try {host.startActivity(Intent(Intent.ACTION_VIEW,uri).addCategory(Intent.CATEGORY_BROWSABLE))}
                            catch(_:RuntimeException){claudeTask {Bridge.loginCancel();"Browser konnte nicht geöffnet werden."}}
                        }
                    }
                    "Bei Claude anmelden, den vollständigen Code kopieren und hier eingeben."
                }
            }.show()
    }
    fun enterCode()=enter(false,true)
    fun cancelClaude()=claudeTask {Bridge.loginCancel();"Anmeldung abgebrochen."}

    /** Both accounts follow the same rule: whatever used the account is switched off, nothing else. */
    fun signOut(reviser:Reviser){
        val openai=reviser==Reviser.OPENAI
        val speech=if(openai)Mode.OPENAI else Mode.CLOUD
        val hears=host.mode==speech
        val corrects=Corrections.enabled(host) && Corrections.reviser(host)==reviser
        val text=listOfNotNull(
            "Die Spracherkennung wechselt zu Vosk.".takeIf{hears},
            "Die Korrektur wird ausgeschaltet.".takeIf{corrects},
            if(openai)"Sona widerruft den Zugang bei OpenAI und löscht ihn samt Modellwahl auf diesem Gerät."
            else "Sona löscht den Zugang auf diesem Gerät. Bei Anthropic wird nichts widerrufen.")
        AlertDialog.Builder(host).setTitle(if(openai)"Von ChatGPT abmelden?" else "Von Claude abmelden?")
            .setMessage(text.joinToString("\n\n"))
            .setNegativeButton("Zurück",null).setPositiveButton("Abmelden"){_,_->
                host.leaveMode(speech)
                if(corrects)Corrections.disable(host)
                if(openai)openaiTask {OpenAi.logout(host)}
                else claudeTask {Account.logout(host);"Lokal abgemeldet."}
            }.show()
    }

    fun credentials(){
        AlertDialog.Builder(host).setTitle("Autorisierter Voice-Zugang")
            .setItems(arrayOf("Access-Token · nur Arbeitsspeicher","OAuth · mit Token-Erneuerung")){_,which->
                enter(which==1)
            }.setNegativeButton("Zurück",null).show()
    }

    fun checkVoice()=claudeTask({voiceNote=it}) {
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

    /** Opens the system browser as a Custom Tab where available, without an extra library. */
    private fun browse(uri:Uri){
        val intent=Intent(Intent.ACTION_VIEW,uri).addCategory(Intent.CATEGORY_BROWSABLE)
            .putExtras(Bundle().apply{putBinder("android.support.customtabs.extra.SESSION",null)})
        host.startActivity(intent)
    }

    private fun startOpenAi(){
        openaiTask {
            val uri=Uri.parse(OpenAi.startLogin(host))
            check(uri.scheme=="https" && uri.authority=="auth.openai.com"){"protocol"}
            host.runOnUiThread {
                if(host.isDestroyed || host.isFinishing){Account.worker.execute{OpenAi.cancelLogin()};return@runOnUiThread}
                try {
                    // Keeps Sona reachable on localhost:1455 while the browser is in front.
                    SignInService.start(host)
                    browse(uri)
                    openai.pending=true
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
        if(!openai.pending)return
        Account.worker.execute {
            val done=try{if(OpenAi.pollLogin(host))"" else null}
                catch(e:Exception){"Anmeldung fehlgeschlagen. "+openaiMessage(e)+openaiDetail()}
            val signedIn=done!=null && OpenAi.signedIn(host)
            host.runOnUiThread {
                if(host.isDestroyed){
                    SignInService.stop(host.applicationContext)
                    Account.worker.execute{OpenAi.cancelLogin()}
                    return@runOnUiThread
                }
                if(!openai.pending)return@runOnUiThread
                if(done==null){main.postDelayed({pollOpenAi()},500);return@runOnUiThread}
                openai.pending=false
                SignInService.stop(host)
                openai.note=done
                openai.signedIn=signedIn
                changed()
                if(signedIn && Corrections.reviser(host)==Reviser.OPENAI && OpenAi.model(host).isEmpty())chooseModel()
            }
        }
    }

    fun cancelOpenAi(){
        openai.pending=false
        SignInService.stop(host)
        openaiTask {OpenAi.cancelLogin();"Anmeldung abgebrochen."}
    }

    fun chooseModel(){
        fun done(note:String){modelBusy=false;modelNote=note;changed()}
        modelBusy=true
        modelNote="Modelle werden geladen …"
        changed()
        Account.worker.execute {
            var problem="Das Abo bietet Sona derzeit kein Modell an."
            val models=try{OpenAi.models(host)}catch(e:Exception){
                problem="Die Modellliste konnte nicht geladen werden. "+openaiMessage(e)+openaiDetail()
                emptyList()
            }catch(_:LinkageError){emptyList()}
            host.runOnUiThread {
                if(host.isDestroyed)return@runOnUiThread
                if(models.isEmpty()){done(problem);return@runOnUiThread}
                done("")
                AlertDialog.Builder(host).setTitle("OpenAI-Modell")
                    .setItems(models.map{
                        if(it.slug==OpenAi.RECOMMENDED)it.name+" · empfohlen" else it.name
                    }.toTypedArray()){_,which->
                        OpenAi.selectModel(host,models[which])
                    }
                    .setNegativeButton("Abbrechen",null)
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

    private fun openaiTask(block:()->String){
        openai.busy=true
        changed()
        Account.worker.execute {
            val result=try{block()}catch(e:Exception){openaiMessage(e)}catch(_:LinkageError){"Native Bibliothek fehlt"}
            val signedIn=OpenAi.signedIn(host)
            host.runOnUiThread {
                if(host.isDestroyed)return@runOnUiThread
                openai.busy=false
                openai.signedIn=signedIn
                openai.note=result
                changed()
            }
        }
    }

    /** Worker thread. Fails if the saved access cannot be read. */
    private fun claudeNote():String {
        Account.status(host)
        return if(Account.temporary)"Gilt nur für diese App-Sitzung." else ""
    }

    private fun claudeTask(show:(String)->Unit={claude.note=it},block:()->String){
        claude.busy=true
        show("Bitte warten …")
        changed()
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
            val signedIn=Account.signedIn(host)
            host.runOnUiThread {
                if(host.isDestroyed)return@runOnUiThread
                claude.busy=false
                claude.pending=pending
                claude.signedIn=signedIn
                show(result)
                changed()
            }
        }
    }

    private fun enter(renew:Boolean,browser:Boolean=false){
        val fields=LinearLayout(host).apply {
            orientation=LinearLayout.VERTICAL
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
            claudeTask {
                try {
                    if(browser)Account.complete(host,bytes) else Account.install(host,id,bytes)
                    claudeNote()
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
