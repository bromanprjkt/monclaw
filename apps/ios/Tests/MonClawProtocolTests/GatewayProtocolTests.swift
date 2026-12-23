import XCTest
@testable import MonClawProtocol

/// swift test (Mac) — belum pernah jalan di VM Linux pembuatnya.
final class GatewayProtocolTests: XCTestCase {
    func testURL() throws {
        XCTAssertEqual(
            try GatewayProtocol.normalizeURL("127.0.0.1").url.absoluteString,
            "ws://127.0.0.1:18789/")
        XCTAssertTrue(try GatewayProtocol.normalizeURL("ws://192.168.1.2/")
            .plaintextWarning)
        XCTAssertFalse(try GatewayProtocol.normalizeURL("ws://127.5.0.9/")
            .plaintextWarning)
        XCTAssertThrowsError(try GatewayProtocol.normalizeURL("ws://user:pass@host/"))
        XCTAssertThrowsError(try GatewayProtocol.normalizeURL("ws://host/?token=x"))
        XCTAssertThrowsError(try GatewayProtocol.normalizeURL("ftp://host/"))
    }

    func testParamsDanEvent() {
        let connect = GatewayProtocol.connectParams(token: "t")
        XCTAssertEqual(connect["minProtocol"] as? Int, 4)
        XCTAssertEqual((connect["auth"] as? [String: String])?["token"], "t")
        XCTAssertNil(GatewayProtocol.connectParams(token: "")["auth"])
        let (state, teks) = GatewayProtocol.chatEventText(payload: [
            "state": "final",
            "message": ["content": [
                ["type": "text", "text": "halo "],
                ["type": "text", "text": "dunia"],
            ]],
        ])
        XCTAssertEqual(state, "final")
        XCTAssertEqual(teks, "halo dunia")
        XCTAssertEqual(GatewayProtocol.backoffMs(attempt: 99, jitterMs: 9999), 30_250)
    }
}
