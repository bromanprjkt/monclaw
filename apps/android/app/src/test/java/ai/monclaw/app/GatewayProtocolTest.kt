package ai.monclaw.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/** ./gradlew testDebugUnitTest — belum pernah jalan di VM pembuatnya. */
class GatewayProtocolTest {
    @Test
    fun urlTernormalisasiDanPeringatan() {
        assertEquals(
            "ws://10.0.2.2:18789/",
            GatewayProtocol.normalizeUrl("10.0.2.2").url,
        )
        assertFalse(GatewayProtocol.normalizeUrl("ws://10.0.2.2/").plaintextWarning)
        assertTrue(GatewayProtocol.normalizeUrl("ws://192.168.1.2/").plaintextWarning)
        assertEquals(
            "wss://gw.example:18789/",
            GatewayProtocol.normalizeUrl("https://gw.example").url,
        )
        for (buruk in listOf("ws://user:pass@host/", "ws://host/?token=x", "ftp://host/")) {
            try {
                GatewayProtocol.normalizeUrl(buruk)
                fail("harus menolak $buruk")
            } catch (expected: IllegalArgumentException) {
                // diharapkan
            }
        }
    }

    @Test
    fun connectDanChatParams() {
        val connect = GatewayProtocol.connectParams("t")
        assertEquals(4, connect.getInt("minProtocol"))
        assertEquals("monclaw-android", connect.getJSONObject("client").getString("id"))
        assertEquals("t", connect.getJSONObject("auth").getString("token"))
        assertFalse(GatewayProtocol.connectParams("").has("auth"))
        assertEquals(
            "agent:main:main",
            GatewayProtocol.chatSendParams("halo", "k1").getString("sessionKey"),
        )
        assertEquals(500L, GatewayProtocol.backoffMs(0))
        assertEquals(30_250L, GatewayProtocol.backoffMs(99, 9999))
    }

    @Test
    fun eventChatDanGalat() {
        val (state, teks) = GatewayProtocol.chatEventText(
            JSONObject(
                """{"state":"final","message":{"content":""" +
                    """[{"type":"text","text":"halo "},{"type":"text","text":"dunia"}]}}""",
            ),
        )
        assertEquals("final", state)
        assertEquals("halo dunia", teks)
        assertEquals(
            "pairing required [PAIRING_REQUIRED]",
            GatewayProtocol.frameError(
                JSONObject(
                    """{"error":{"message":"pairing required",""" +
                        """"details":{"code":"PAIRING_REQUIRED"}}}""",
                ),
            ),
        )
    }
}
