package ai.monclaw.app

import android.os.Bundle
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicLong

/**
 * Klien scaffolding protokol gateway MonClaw v4.
 * Alur: tunggu event connect.challenge -> req connect -> hello-ok ->
 * req/res berkorelasi id + event chat. Bentuk frame sama dengan
 * apps/shared/monclaw-client. Token hanya di memori (belum Keystore).
 * BELUM PERNAH DIKOMPILASI di VM Linux pembuatnya (tanpa Android SDK).
 */
class MainActivity : AppCompatActivity() {

    private val http = OkHttpClient()
    private var ws: WebSocket? = null
    private val nextId = AtomicLong(1)
    private lateinit var logView: TextView
    private lateinit var urlInput: EditText
    private lateinit var tokenInput: EditText
    private lateinit var messageInput: EditText

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        // Emulator: 10.0.2.2 = host. Perangkat fisik: ganti alamat LAN gateway.
        urlInput = EditText(this).apply { setText("ws://10.0.2.2:18789/"); hint = "URL gateway" }
        tokenInput = EditText(this).apply {
            hint = "Token gateway (kosong bila tanpa auth)"
            inputType = android.text.InputType.TYPE_CLASS_TEXT or
                android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD
        }
        messageInput = EditText(this).apply { hint = "Pesan ke agen" }
        logView = TextView(this)
        val scroll = ScrollView(this).apply { addView(logView) }
        root.addView(urlInput)
        root.addView(tokenInput)
        root.addView(Button(this).apply {
            text = "Hubungkan"
            setOnClickListener { hubungkan() }
        })
        root.addView(Button(this).apply {
            text = "Cek health"
            setOnClickListener { kirimReq("health", JSONObject()) }
        })
        root.addView(messageInput)
        root.addView(Button(this).apply {
            text = "Kirim chat.send"
            setOnClickListener {
                val pesan = messageInput.text.toString().trim()
                if (pesan.isNotEmpty()) {
                    kirimReq("chat.send", JSONObject()
                        .put("sessionKey", "agent:main:main")
                        .put("message", pesan)
                        .put("idempotencyKey", "android-${System.currentTimeMillis()}-${nextId.get()}"))
                }
            }
        })
        root.addView(scroll)
        setContentView(root)
    }

    private fun log(baris: String) {
        runOnUiThread { logView.append(baris + "\n") }
    }

    private fun kirimReq(method: String, params: JSONObject) {
        val socket = ws ?: run { log("belum terhubung"); return }
        val frame = JSONObject()
            .put("type", "req")
            .put("id", "req-${nextId.getAndIncrement()}")
            .put("method", method)
            .put("params", params)
        socket.send(frame.toString())
    }

    private fun hubungkan() {
        ws?.close(1000, null)
        val url = urlInput.text.toString().trim()
        log("menghubungkan ke $url ...")
        val request = Request.Builder().url(url).build()
        ws = http.newWebSocket(request, object : WebSocketListener() {
            override fun onMessage(webSocket: WebSocket, text: String) {
                val frame = runCatching { JSONObject(text) }.getOrNull()
                    ?: run { log("frame bukan JSON"); return }
                when {
                    frame.optString("type") == "event" &&
                        frame.optString("event") == "connect.challenge" -> {
                        val params = JSONObject()
                            .put("minProtocol", 4)
                            .put("maxProtocol", 4)
                            .put("client", JSONObject()
                                .put("id", "monclaw-android")
                                .put("version", "0.1.0")
                                .put("platform", "android")
                                .put("mode", "ui"))
                            .put("role", "operator")
                            .put("scopes", JSONArray(listOf(
                                "operator.read", "operator.write",
                                "operator.sessions.read", "operator.sessions.write")))
                            .put("caps", JSONArray())
                            .put("commands", JSONArray())
                            .put("permissions", JSONObject())
                        val token = tokenInput.text.toString()
                        if (token.isNotEmpty()) {
                            params.put("auth", JSONObject().put("token", token))
                        }
                        kirimReq("connect", params)
                    }
                    frame.optString("type") == "res" -> {
                        val payload = frame.optJSONObject("payload")
                        if (frame.optBoolean("ok") && payload?.optString("type") == "hello-ok") {
                            log("terhubung: hello-ok protocol=${payload.optInt("protocol")}")
                        } else if (frame.optBoolean("ok")) {
                            log("res ok: $payload")
                        } else {
                            log("res galat: ${frame.optJSONObject("error")}")
                        }
                    }
                    frame.optString("type") == "event" -> {
                        log("event ${frame.optString("event")}: ${frame.optJSONObject("payload")}")
                    }
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                log("WebSocket gagal: ${t.message} (gateway jalan? URL benar?)")
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                log("koneksi ditutup (kode $code)")
            }
        })
    }

    override fun onDestroy() {
        ws?.close(1000, null)
        super.onDestroy()
    }
}
