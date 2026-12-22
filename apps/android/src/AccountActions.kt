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
internal class AccountActions(private val host:Activity,private val changed:()->Unit) {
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
        anthropicTask {anthropicNote()}
    }

    /** The saved access stays in use until the new sign-in succeeds. */
    fun signIn(r:CloudProvider)=if(r==CloudProvider.OPENAI)signInOpenAi() else signInAnthropic()
    private fun question(r:CloudProvider)="Bei ${r.company} ${if(host.saved(r))"neu " else ""}anmelden?"

    private fun signInOpenAi(){
        AlertDialog.Builder(host).setTitle(question(CloudProvider.OPENAI))
            .setMessage("Sona nutzt dein ChatGPT-Abo für die Textkorrektur und, wenn du sie auswählst, für die Spracherkennung, ohne API-Key. Die Anmeldung öffnet sich im Browser. Danach leitet der Browser an Sona auf diesem Gerät zurück (localhost, Port 1455). Sona meldet sich dabei wie die Codex CLI an. Dieser Weg ist für Android-Apps nicht offiziell dokumentiert. Bei Plus teilt sich Sona das Fünf-Stunden-Kontingent mit anderen Apps, die das Abo nutzen.")
            .setNegativeButton("Zurück",null).setPositiveButton("Browser öffnen"){_,_->startOpenAi()}.show()
    }

    private fun signInAnthropic(){
        AlertDialog.Builder(host).setTitle(question(CloudProvider.ANTHROPIC))
            .setMessage("Dieser experimentelle Login nutzt die öffentliche Client-ID von Claude Code. Auch wenn im Browser Claude Code steht, erhält Sona die Tokens und ersetzt bei Erfolg den bisherigen Zugang. Anthropic schließt diesen Login für Drittanbieter-Apps aus. Nur mit ausdrücklicher Genehmigung verwenden.")
            .setNegativeButton("Zurück",null).setPositiveButton("Browser öffnen"){_,_->
                anthropicTask {
                    val uri=Uri.parse(Bridge.anthropicLoginStart())
                    check(uri.scheme=="https" && uri.authority=="claude.ai")
                    host.runOnUiThread {
                        if(!host.isDestroyed && !host.isFinishing){
                            try {host.startActivity(Intent(Intent.ACTION_VIEW,uri).addCategory(Intent.CATEGORY_BROWSABLE))}
                            catch(_:RuntimeException){anthropicTask {Bridge.anthropicLoginCancel();"Browser konnte nicht geöffnet werden."}}
                        }
                    }
                    "Bei Claude anmelden, den vollständigen Code kopieren und hier eingeben."
                }
            }.show()
    }
    fun cancelAnthropic()=anthropicTask {Bridge.anthropicLoginCancel();"Anmeldung abgebrochen."}

    /** Both accounts follow the same rule: whatever used the account is switched off, nothing else. */
    fun signOut(provider:CloudProvider){
        val openai=provider==CloudProvider.OPENAI
        val hears=host.mode==provider.mode
        val corrects=Corrections.uses(host,provider)
        val text=listOfNotNull(
            "Die Spracherkennung wechselt zu Vosk.".takeIf{hears},
            "Die Korrektur wird ausgeschaltet.".takeIf{corrects},
            if(openai)"Sona widerruft den Zugang bei OpenAI und löscht ihn samt Modellwahl auf diesem Gerät."
            else "Sona löscht den Zugang auf diesem Gerät. Bei Anthropic wird nichts widerrufen.")
        AlertDialog.Builder(host).setTitle("Von ${provider.company} abmelden?")
            .setMessage(text.joinToString("\n\n"))
            .setNegativeButton("Zurück",null).setPositiveButton("Abmelden"){_,_->
                host.leaveMode(provider.mode)
                if(corrects)Corrections.disable(host)
                if(openai)openaiTask {OpenAiAccount.logout(host)}
                else anthropicTask {AnthropicAccount.logout(host);"Lokal abgemeldet."}
            }.show()
    }

    fun checkVoice()=anthropicTask({voiceNote=it}) {
        AnthropicAccount.restore(host)
        check(host.mode==SpeechMode.ANTHROPIC){"cancelled"}
        val language=Bridge.anthropicStart(false,host.systemLanguageTag())
        try {
            while(Bridge.ready().isEmpty()){
                check(host.mode==SpeechMode.ANTHROPIC && !host.isDestroyed){"cancelled"}
                Thread.sleep(25)
            }
            host.noteAccess(CloudProvider.ANTHROPIC,null)
            "Verbunden · language=$language · "+AnthropicAccount.status(host)
        } catch(e:Exception){
            host.noteAccess(CloudProvider.ANTHROPIC,e.message ?: "")
            throw e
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
            val uri=Uri.parse(OpenAiAccount.startLogin(host))
            check(uri.scheme=="https" && uri.authority=="auth.openai.com"){"protocol"}
            host.runOnUiThread {
                if(host.isDestroyed || host.isFinishing){Engine.worker.execute{OpenAiAccount.cancelLogin()};return@runOnUiThread}
                try {
                    // Keeps Sona reachable on localhost:1455 while the browser is in front.
                    SignInService.start(host)
                    browse(uri)
                    openai.pending=true
                    pollOpenAi()
                } catch(_:RuntimeException){
                    SignInService.stop(host)
                    openaiTask {OpenAiAccount.cancelLogin();"Browser konnte nicht geöffnet werden."}
                }
            }
            "Im Browser mit ChatGPT anmelden. Sona wartet bis zu fünf Minuten."
        }
    }

    /** Short polls on the shared worker, so the keyboard is never blocked by the sign-in. */
    private fun pollOpenAi(){
        if(!openai.pending)return
        Engine.worker.execute {
            val done=try{if(OpenAiAccount.pollLogin(host))"" else null}
                catch(e:Exception){"Anmeldung fehlgeschlagen. "+openaiMessage(e)+openaiDetail()}
            val signedIn=done!=null && OpenAiAccount.signedIn(host)
            host.runOnUiThread {
                if(host.isDestroyed){
                    SignInService.stop(host.applicationContext)
                    Engine.worker.execute{OpenAiAccount.cancelLogin()}
                    return@runOnUiThread
                }
                if(!openai.pending)return@runOnUiThread
                if(done==null){main.postDelayed({pollOpenAi()},500);return@runOnUiThread}
                openai.pending=false
                SignInService.stop(host)
                openai.note=done
                openai.signedIn=signedIn
                changed()
                if(signedIn && Corrections.provider(host)==CloudProvider.OPENAI && OpenAiAccount.model(host).isEmpty())chooseModel()
            }
        }
    }

    fun cancelOpenAi(){
        openai.pending=false
        SignInService.stop(host)
        openaiTask {OpenAiAccount.cancelLogin();"Anmeldung abgebrochen."}
    }

    /** Picking a model also makes OpenAI correct. Closing the list changes nothing. */
    fun chooseModel(){
        fun done(note:String){modelBusy=false;modelNote=note;changed()}
        modelBusy=true
        modelNote="Modelle werden geladen …"
        changed()
        Engine.worker.execute {
            var problem="Das Abo bietet Sona derzeit kein Modell an."
            val models=try{OpenAiAccount.models(host)}catch(e:Exception){
                host.noteAccess(CloudProvider.OPENAI,e.message ?: "")
                problem="Die Modellliste konnte nicht geladen werden. "+openaiMessage(e)+openaiDetail()
                emptyList()
            }catch(_:LinkageError){emptyList()}
            host.runOnUiThread {
                if(host.isDestroyed)return@runOnUiThread
                if(models.isEmpty()){done(problem);return@runOnUiThread}
                done("")
                AlertDialog.Builder(host).setTitle("OpenAI-Modell")
                    .setSingleChoiceItems(models.map{
                        if(it.slug==OpenAiAccount.RECOMMENDED)it.name+" · empfohlen" else it.name
                    }.toTypedArray(),models.indexOfFirst{it.slug==OpenAiAccount.model(host)}){dialog,which->
                        OpenAiAccount.selectModel(host,models[which])
                        Corrections.choose(host,CloudProvider.OPENAI)
                        dialog.dismiss()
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
        "login","missing or invalid authorization"->"Nicht angemeldet oder Zugang abgelehnt. Bitte bei OpenAI anmelden."
        "server refused the request (HTTP 403)"->"OpenAI erlaubt Sona die Nutzung des Abos nicht. Es wurde nichts gespeichert."
        "stored login and legacy file differ, migration stopped"->"Anderes OpenAI-Konto. Zum Wechseln zuerst abmelden."
        "operation timed out"->"Keine Antwort innerhalb der Wartezeit."
        "session cancelled"->"Anmeldung abgebrochen."
        "transport failed"->"Verbindung fehlgeschlagen."
        "server refused the request (HTTP 429)"->"Kontingent des Abos aufgebraucht. Später erneut versuchen."
        else->"Anmeldung oder Schlüsselspeicher prüfen."
    }

    private fun openaiTask(block:()->String){
        openai.busy=true
        changed()
        Engine.worker.execute {
            val result=try{block()}catch(e:Exception){openaiMessage(e)}catch(_:LinkageError){"Native Bibliothek fehlt"}
            val signedIn=OpenAiAccount.signedIn(host)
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
    private fun anthropicNote():String {
        AnthropicAccount.status(host)
        return ""
    }

    private fun anthropicTask(show:(String)->Unit={claude.note=it},block:()->String){
        claude.busy=true
        show("Bitte warten …")
        changed()
        Engine.worker.execute {
            val result=try{block()}catch(e:Exception){
                when(e.message){
                    "expired"->"Zeit für die Anmeldung überschritten. Bitte erneut im Browser anmelden."
                    "cancelled"->"Prüfung abgebrochen"
                    "login","missing or invalid authorization"->"Zugang fehlt oder wurde abgelehnt."
                    "transport failed","operation timed out"->"Verbindung fehlgeschlagen."
                    "server refused the request (HTTP 403)"->"Kein Zugriff auf die Anthropic-Spracherkennung."
                    "server refused the request (HTTP 429)"->"Limit erreicht. Später erneut versuchen."
                    else ->"Zugang oder Schlüsselspeicher prüfen."
                }
            }catch(_:LinkageError){"Native Bibliothek fehlt"}
            val pending=try{Bridge.anthropicLoginClient().isNotEmpty()}catch(_:Exception){false}catch(_:LinkageError){false}
            val signedIn=AnthropicAccount.signedIn(host)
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

    fun enterCode(){
        val code=EditText(host).apply {
            hint="Code oder Code#state"
            isSaveEnabled=false
            inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions=EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            setSingleLine()
        }
        val dialog=AlertDialog.Builder(host).setTitle("Autorisierungscode")
            .setMessage("Den vollständigen Code aus dem Browser einfügen. Nur für diese Anmeldung gültig. Nach 10 Minuten oder einem Prozessneustart bitte neu anmelden.")
            .setView(LinearLayout(host).apply {
                setPadding(host.dp(20),host.dp(6),host.dp(20),0)
                importantForAutofill=View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
                addView(code,Params(-1,-2))
            }).setNegativeButton("Abbrechen",null)
            .setPositiveButton("Übernehmen",null).create()
        dialog.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        dialog.setOnDismissListener {code.text.clear()}
        dialog.show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val chars=code.text
            if(chars.isEmpty() || chars.length>16428 || chars.any{it.code !in 33..126} || chars.startsWith("sk-ant-api")){
                code.error="Vollständigen Code ohne Leerzeichen einfügen"
                return@setOnClickListener
            }
            val bytes=ByteArray(chars.length){chars[it].code.toByte()}
            chars.clear()
            dialog.dismiss()
            anthropicTask {
                try {
                    AnthropicAccount.complete(host,bytes)
                    anthropicNote()
                } catch(e:Exception){
                    if(e.message=="missing or invalid authorization")
                        "Code ungültig oder abgelehnt. Bitte erneut bei Anthropic anmelden."
                    else throw e
                }
                finally {bytes.fill(0)}
            }
        }
    }
}
