package ai.monclaw.app

import org.json.JSONArray
import org.json.JSONObject

/**
 * Bentuk frame protokol gateway v4, cerminan
 * apps/shared/monclaw-client (crate Rust itu acuan; FFI belum ada).
 * Murni org.json agar bisa diuji unit test JVM (src/test).
 */
object GatewayProtocol {
    const val PROTOCOL_VERSION = 4
    const val MAIN_SESSION_KEY = "agent:main:main"
    val OPERATOR_SCOPES = listOf(
        "operator.read", "operator.write",
        "operator.sessions.read", "operator.sessions.write",
    )

    data class NormalizedUrl(
        val url: String,
        val secure: Boolean,
        val host: String,
        val plaintextWarning: Boolean,
    )

    /** Normalisasi URL gateway; lempar IllegalArgumentException bila buruk. */
    fun normalizeUrl(raw: String): NormalizedUrl {
        val teks = raw.trim()
        require(teks.isNotEmpty()) { "URL gateway kosong" }
        require(teks.none { it.isWhitespace() || it.isISOControl() }) {
            "URL gateway memuat spasi/karakter kontrol"
        }
        var secure = false
        var rest = teks
        for ((skema, aman) in listOf(
            "wss://" to true, "ws://" to false,
            "https://" to true, "http://" to false,
        )) {
            if (teks.startsWith(skema)) {
                secure = aman
                rest = teks.removePrefix(skema)
                break
            }
        }
        require(!rest.contains("://")) { "skema URL tidak didukung: $teks" }
        require(!rest.contains('@')) { "URL gateway tidak boleh memuat kredensial" }
        val slash = rest.indexOf('/')
        val otoritas = if (slash >= 0) rest.substring(0, slash) else rest
        val path = if (slash >= 0) rest.substring(slash) else "/"
        require(!path.contains('?') && !path.contains('#')) {
            "URL gateway tidak boleh memuat query/fragment"
        }
        val host: String
        var port = 18789
        if (otoritas.startsWith("[")) {
            val tutup = otoritas.indexOf(']')
            require(tutup > 0) { "otoritas tidak valid: $otoritas" }
            host = otoritas.substring(0, tutup + 1)
            val sisa = otoritas.substring(tutup + 1)
            if (sisa.isNotEmpty()) {
                require(sisa.startsWith(":") && sisa.drop(1).all { it.isDigit() }) {
                    "otoritas tidak valid: $otoritas"
                }
                port = sisa.drop(1).toInt()
            }
        } else {
            val titikDua = otoritas.lastIndexOf(':')
            if (titikDua > 0 && otoritas.substring(titikDua + 1).all { it.isDigit() } &&
                otoritas.substring(titikDua + 1).isNotEmpty()
            ) {
                host = otoritas.substring(0, titikDua)
                port = otoritas.substring(titikDua + 1).toInt()
            } else {
                host = otoritas
            }
        }
        require(host.isNotEmpty()) { "host gateway kosong" }
        require(port in 1..65535) { "port gateway tidak valid: $port" }
        val hostPolos = host.trim('[', ']')
        require(hostPolos.all { it.isLetterOrDigit() || it in "-._:" }) {
            "host gateway tidak valid: $host"
        }
        val loopback = host == "localhost" || host == "[::1]" ||
            host == "10.0.2.2" || // alias host dari emulator Android
            (host.startsWith("127.") && host.split(".").size == 4 &&
                host.split(".").all { it.toIntOrNull()?.let { n -> n in 0..255 } == true })
        return NormalizedUrl(
            url = "${if (secure) "wss" else "ws"}://$host:$port$path",
            secure = secure,
            host = host,
            plaintextWarning = !secure && !loopback,
        )
    }

    fun reqFrame(id: String, method: String, params: JSONObject): JSONObject =
        JSONObject()
            .put("type", "req")
            .put("id", id)
            .put("method", method)
            .put("params", params)

    fun connectParams(token: String, version: String = "0.1.0"): JSONObject {
        val params = JSONObject()
            .put("minProtocol", PROTOCOL_VERSION)
            .put("maxProtocol", PROTOCOL_VERSION)
            .put(
                "client", JSONObject()
                    .put("id", "monclaw-android")
                    .put("version", version)
                    .put("platform", "android")
                    .put("mode", "ui"),
            )
            .put("role", "operator")
            .put("scopes", JSONArray(OPERATOR_SCOPES))
            .put("caps", JSONArray())
            .put("commands", JSONArray())
            .put("permissions", JSONObject())
        if (token.isNotEmpty()) {
            params.put("auth", JSONObject().put("token", token))
        }
        return params
    }

    fun chatSendParams(message: String, idempotencyKey: String): JSONObject =
        JSONObject()
            .put("sessionKey", MAIN_SESSION_KEY)
            .put("message", message)
            .put("idempotencyKey", idempotencyKey)

    /** Event chat -> (state, teks); delta/final/error seperti server. */
    fun chatEventText(payload: JSONObject?): Pair<String, String> {
        if (payload == null) return "?" to ""
        val state = payload.optString("state", "?")
        val teks = when (state) {
            "delta" -> payload.optString("deltaText")
            "error" -> payload.optString("errorMessage", "error chat")
            "final" -> {
                val isi = payload.optJSONObject("message")?.opt("content")
                when (isi) {
                    is String -> isi
                    is JSONArray -> buildString {
                        for (i in 0 until isi.length()) {
                            append(isi.optJSONObject(i)?.optString("text") ?: "")
                        }
                    }
                    else -> ""
                }
            }
            else -> ""
        }
        return state to teks
    }

    fun frameError(frame: JSONObject): String {
        val error = frame.optJSONObject("error")
        val pesan = error?.optString("message")?.takeIf { it.isNotEmpty() }
            ?: "error gateway"
        val kode = error?.optJSONObject("details")?.optString("code")
            ?.takeIf { it.isNotEmpty() }
        return if (kode != null) "$pesan [$kode]" else pesan
    }

    fun backoffMs(attempt: Int, jitterMs: Long = 0): Long {
        val dasar = 500L shl attempt.coerceIn(0, 6)
        return minOf(dasar, 30_000L) + jitterMs.coerceIn(0, 250)
    }
}
