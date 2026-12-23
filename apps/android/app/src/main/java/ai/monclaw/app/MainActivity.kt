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
import org.json.JSONObject
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

/**
 * Klien scaffolding protokol gateway MonClaw v4.
 * Alur: tunggu event connect.challenge -> req connect -> hello-ok ->
 * req/res berkorelasi id + event chat. Bentuk frame di
 * [GatewayProtocol]. Token hanya di memori (belum Keystore).
 * BELUM PERNAH DIKOMPILASI di VM Linux pembuatnya (tanpa Android SDK).
 */
class MainActivity : AppCompatActivity() {

    private val http = OkHttpClient.Builder()
        .pingInterval(30, TimeUnit.SECONDS) // selaras tick gateway 30 dtk
        .build()
    private var ws: WebSocket? = null
    @Volatile private var terhubung = false
    private val nextId = AtomicLong(1)
    private lateinit var logView: TextView
    private lateinit var urlInput: EditText
    private lateinit var tokenInput: EditText
    private lateinit var messageInput: EditText
    private lateinit var healthButton: Button
    private lateinit var sendButton: Button
    private lateinit var disconnectButton: Button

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
        disconnectButton = Button(this).apply {
            text = "Putuskan"
            isEnabled = false
            setOnClickListener { ws?.close(1000, null) }
        }
        root.addView(disconnectButton)
        healthButton = Button(this).apply {
            text = "Cek health"
            isEnabled = false
            setOnClickListener { kirimReq("health", JSONObject()) }
        }
        root.addView(healthButton)
        root.addView(messageInput)
        sendButton = Button(this).apply {
            text = "Kirim chat.send"
            isEnabled = false
            setOnClickListener {
                val pesan = messageInput.text.toString().trim()
                if (pesan.isNotEmpty()) {
                    kirimReq(
                        "chat.send",
                        GatewayProtocol.chatSendParams(
                            pesan,
                            "android-${System.currentTimeMillis()}-${nextId.get()}",
                        ),
                    )
                }
            }
        }
        root.addView(sendButton)
        root.addView(scroll)
        setContentView(root)
    }

    private fun log(baris: String) {
        runOnUiThread {
            logView.append(baris + "\n")
            if (logView.text.length > 100_000) {
                logView.text = logView.text.takeLast(50_000)
            }
        }
    }

    private fun setTerhubung(siap: Boolean) {
        terhubung = siap
        runOnUiThread {
            healthButton.isEnabled = siap
            sendButton.isEnabled = siap
            disconnectButton.isEnabled = ws != null
        }
    }

    private fun kirimReq(method: String, params: JSONObject) {
        val socket = ws ?: run { log("belum terhubung"); return }
        if (method != "connect" && !terhubung) {
            log("belum hello-ok, tunggu terhubung dulu")
            return
        }
        val frame = GatewayProtocol.reqFrame(
            "req-${nextId.getAndIncrement()}", method, params,
        )
        if (!socket.send(frame.toString())) {
            log("gagal mengirim $method (soket tertutup?)")
        }
    }

    private fun hubungkan() {
        val tujuan = try {
            GatewayProtocol.normalizeUrl(urlInput.text.toString())
        } catch (e: IllegalArgumentException) {
            log("URL tidak valid: ${e.message}")
            return
        }
        if (tujuan.plaintextWarning) {
            log("PERINGATAN: ws:// non-loopback, token/pesan plaintext. Pakai wss:// untuk remote.")
        }
        ws?.close(1000, null)
        setTerhubung(false)
        log("menghubungkan ke ${tujuan.url} ...")
        val request = try {
            Request.Builder().url(tujuan.url).build()
        } catch (e: IllegalArgumentException) {
            log("URL ditolak OkHttp: ${e.message}")
            return
        }
        ws = http.newWebSocket(request, object : WebSocketListener() {
            override fun onMessage(webSocket: WebSocket, text: String) {
                if (webSocket !== ws) return // soket lama yang sudah diganti
                val frame = runCatching { JSONObject(text) }.getOrNull()
                    ?: run { log("frame bukan JSON"); return }
                when {
                    frame.optString("type") == "event" &&
                        frame.optString("event") == "connect.challenge" -> {
                        kirimReq(
                            "connect",
                            GatewayProtocol.connectParams(tokenInput.text.toString()),
                        )
                    }
                    frame.optString("type") == "res" -> {
                        val payload = frame.optJSONObject("payload")
                        when {
                            frame.optBoolean("ok") &&
                                payload?.optString("type") == "hello-ok" -> {
                                log(
                                    "terhubung: hello-ok protocol=" +
                                        "${payload.optInt("protocol")} metode=" +
                                        "${payload.optJSONObject("features")
                                            ?.optJSONArray("methods")?.length() ?: "?"}",
                                )
                                setTerhubung(true)
                            }
                            frame.optBoolean("ok") -> log("res ok: $payload")
                            else -> log("res galat: ${GatewayProtocol.frameError(frame)}")
                        }
                    }
                    frame.optString("type") == "event" &&
                        frame.optString("event") == "chat" -> {
                        val (state, teks) = GatewayProtocol.chatEventText(
                            frame.optJSONObject("payload"),
                        )
                        log("chat $state: $teks")
                    }
                    frame.optString("type") == "event" &&
                        frame.optString("event") != "tick" -> {
                        log("event ${frame.optString("event")}")
                    }
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                if (webSocket !== ws) return
                log("WebSocket gagal: ${t.message} (gateway jalan? URL benar?)")
                ws = null
                setTerhubung(false)
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                if (webSocket !== ws) return
                log("koneksi ditutup (kode $code)")
                ws = null
                setTerhubung(false)
            }
        })
        runOnUiThread { disconnectButton.isEnabled = true }
    }

    override fun onDestroy() {
        ws?.close(1000, null)
        ws = null
        super.onDestroy()
    }
}
