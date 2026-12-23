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
    private fun question(r:CloudProvider)=t(if(host.saved(r))"sign-in.ask-again" else "sign-in.ask","name" to r.company)

    private fun signInOpenAi(){
        AlertDialog.Builder(host).setTitle(question(CloudProvider.OPENAI))
            .setMessage(t("openai.about"))
            .setNegativeButton(t("dialog.back"),null).setPositiveButton(t("sign-in.open")){_,_->startOpenAi()}.show()
    }

    private fun signInAnthropic(){
        AlertDialog.Builder(host).setTitle(question(CloudProvider.ANTHROPIC))
            .setMessage(t("anthropic.about"))
            .setNegativeButton(t("dialog.back"),null).setPositiveButton(t("sign-in.open")){_,_->
                anthropicTask {
                    val uri=Uri.parse(Bridge.anthropicLoginStart())
                    check(uri.scheme=="https" && uri.authority=="claude.ai")
                    host.runOnUiThread {
                        if(!host.isDestroyed && !host.isFinishing){
                            try {host.startActivity(Intent(Intent.ACTION_VIEW,uri).addCategory(Intent.CATEGORY_BROWSABLE))}
                            catch(_:RuntimeException){anthropicTask {Bridge.anthropicLoginCancel();t("sign-in.browser")}}
                        }
                    }
                    t("anthropic.waiting")
                }
            }.show()
    }
    fun cancelAnthropic()=anthropicTask {Bridge.anthropicLoginCancel();t("sign-in.cancelled")}

    /** Both accounts follow the same rule: whatever used the account is switched off, nothing else. */
    fun signOut(provider:CloudProvider){
        val openai=provider==CloudProvider.OPENAI
        val hears=host.mode==provider.mode
        val corrects=Corrections.uses(host,provider)
        val text=listOfNotNull(
            t("sign-out.speech").takeIf{hears},
            t("sign-out.correction").takeIf{corrects},
            t(if(openai)"openai.leaving" else "anthropic.leaving"))
        AlertDialog.Builder(host).setTitle(t("sign-out.ask","name" to provider.company))
            .setMessage(text.joinToString("\n\n"))
            .setNegativeButton(t("dialog.back"),null).setPositiveButton(t("account.sign-out")){_,_->
                host.leaveMode(provider.mode)
                if(corrects)Corrections.disable(host)
                if(openai)openaiTask {OpenAiAccount.logout(host)}
                else anthropicTask {AnthropicAccount.logout(host);t("sign-out.local")}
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
            t("diagnostics.connected")+" · language=$language · "+AnthropicAccount.status(host)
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
                    openaiTask {OpenAiAccount.cancelLogin();t("sign-in.browser")}
                }
            }
            t("openai.waiting")
        }
    }

    /** Short polls on the shared worker, so the keyboard is never blocked by the sign-in. */
    private fun pollOpenAi(){
        if(!openai.pending)return
        Engine.worker.execute {
            val done=try{if(OpenAiAccount.pollLogin(host))"" else null}
                catch(e:Exception){t("access.failed")+" "+openaiMessage(e)+openaiDetail()}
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
        openaiTask {OpenAiAccount.cancelLogin();t("sign-in.cancelled")}
    }

    /** Picking a model also makes OpenAI correct. Closing the list changes nothing. */
    fun chooseModel(){
        fun done(note:String){modelBusy=false;modelNote=note;changed()}
        modelBusy=true
        modelNote=t("model.loading")
        changed()
        Engine.worker.execute {
            var problem=t("model.none")
            val models=try{OpenAiAccount.models(host)}catch(e:Exception){
                host.noteAccess(CloudProvider.OPENAI,e.message ?: "")
                problem=t("model.failed")+" "+openaiMessage(e)+openaiDetail()
                emptyList()
            }catch(_:LinkageError){emptyList()}
            host.runOnUiThread {
                if(host.isDestroyed)return@runOnUiThread
                if(models.isEmpty()){done(problem);return@runOnUiThread}
                done("")
                AlertDialog.Builder(host).setTitle(t("model.title"))
                    .setSingleChoiceItems(models.map{
                        if(it.slug==OpenAiAccount.RECOMMENDED)t("model.recommended","name" to it.name) else it.name
                    }.toTypedArray(),models.indexOfFirst{it.slug==OpenAiAccount.model(host)}){dialog,which->
                        OpenAiAccount.selectModel(host,models[which])
                        Corrections.choose(host,CloudProvider.OPENAI)
                        dialog.dismiss()
                    }
                    .setNegativeButton(t("dialog.cancel"),null)
                    .show()
            }
        }
    }

    /** Worker thread. Step, HTTP status and error code of the last failure, if any. */
    private fun openaiDetail():String {
        val detail=try{Bridge.openaiReport()}catch(_:Exception){""}catch(_:LinkageError){""}
        return if(detail.isEmpty()) "" else "\nDetails: $detail"
    }

    private fun openaiMessage(e:Exception)=t(when(e.message){
        "login",DENIED->"openai.refused"
        "server refused the request (HTTP 403)"->"openai.forbidden"
        "operation timed out"->"openai.timeout"
        "session cancelled"->"sign-in.cancelled"
        "transport failed"->"sign-in.network"
        "server refused the request (HTTP 429)"->"openai.quota"
        else->"openai.other"
    })

    private fun openaiTask(block:()->String){
        openai.busy=true
        changed()
        Engine.worker.execute {
            val result=try{block()}catch(e:Exception){openaiMessage(e)}catch(_:LinkageError){NO_LIBRARY}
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
        show(t("account.wait"))
        changed()
        Engine.worker.execute {
            val result=try{block()}catch(e:Exception){
                t(when(e.message){
                    "expired"->"anthropic.timeout"
                    "cancelled"->"diagnostics.check-cancelled"
                    "login",DENIED->"access.refused"
                    "transport failed","operation timed out"->"sign-in.network"
                    "server refused the request (HTTP 403)"->"access.forbidden"
                    "server refused the request (HTTP 429)"->"anthropic.quota"
                    else ->"anthropic.other"
                })
            }catch(_:LinkageError){NO_LIBRARY}
            val pending=try{Bridge.anthropicLoginPending().isNotEmpty()}catch(_:Exception){false}catch(_:LinkageError){false}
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
            hint=t("account.code")
            isSaveEnabled=false
            inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions=EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            setSingleLine()
        }
        val dialog=AlertDialog.Builder(host).setTitle(t("account.code"))
            .setMessage(t("account.code-hint"))
            .setView(LinearLayout(host).apply {
                setPadding(host.dp(20),host.dp(6),host.dp(20),0)
                importantForAutofill=View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
                addView(code,Params(-1,-2))
            }).setNegativeButton(t("dialog.cancel"),null)
            .setPositiveButton(t("account.code-accept"),null).create()
        dialog.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        dialog.setOnDismissListener {code.text.clear()}
        dialog.show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val chars=code.text
            if(chars.isEmpty() || chars.length>16428 || chars.any{it.code !in 33..126} || chars.startsWith("sk-ant-api")){
                code.error=t("account.code-invalid")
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
                    if(e.message==DENIED)t("anthropic.refused")
                    else throw e
                }
                finally {bytes.fill(0)}
            }
        }
    }
}
