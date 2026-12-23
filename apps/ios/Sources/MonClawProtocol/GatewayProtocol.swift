import Foundation

/// Bentuk frame protokol gateway v4, cerminan
/// `apps/shared/monclaw-client`. Foundation saja (tanpa SwiftUI)
/// agar bisa diuji `swift test` di Mac dan dipakai ulang macOS.
/// BELUM PERNAH DIKOMPILASI di VM Linux pembuatnya (tanpa Xcode).
public enum GatewayProtocol {
    public static let version = 4
    public static let mainSessionKey = "agent:main:main"
    public static let operatorScopes = [
        "operator.read", "operator.write",
        "operator.sessions.read", "operator.sessions.write",
    ]

    public struct NormalizedURL: Equatable {
        public let url: URL
        public let secure: Bool
        public let host: String
        public let plaintextWarning: Bool
    }

    public enum ProtocolError: LocalizedError, Equatable {
        case message(String)
        public var errorDescription: String? {
            switch self { case .message(let pesan): return pesan }
        }
    }

    public static func isLoopbackHost(_ host: String) -> Bool {
        if host == "localhost" || host == "[::1]" || host == "::1" { return true }
        let bagian = host.split(separator: ".")
        return bagian.count == 4 && bagian[0] == "127"
            && bagian.allSatisfy { Int($0).map { (0...255).contains($0) } ?? false }
    }

    /// Normalisasi URL gateway; tolak kredensial/query (token tidak
    /// boleh jalan di URL).
    public static func normalizeURL(_ raw: String) throws -> NormalizedURL {
        let teks = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !teks.isEmpty else { throw ProtocolError.message("URL gateway kosong") }
        guard teks.rangeOfCharacter(from: .whitespacesAndNewlines) == nil else {
            throw ProtocolError.message("URL gateway memuat spasi")
        }
        var secure = false
        var rest = teks
        for (skema, aman) in [("wss://", true), ("ws://", false),
                              ("https://", true), ("http://", false)] {
            if teks.hasPrefix(skema) {
                secure = aman
                rest = String(teks.dropFirst(skema.count))
                break
            }
        }
        guard !rest.contains("://") else {
            throw ProtocolError.message("skema URL tidak didukung: \(teks)")
        }
        guard !rest.contains("@") else {
            throw ProtocolError.message("URL gateway tidak boleh memuat kredensial")
        }
        let slash = rest.firstIndex(of: "/")
        let otoritas = slash.map { String(rest[..<$0]) } ?? rest
        let path = slash.map { String(rest[$0...]) } ?? "/"
        guard !path.contains("?"), !path.contains("#") else {
            throw ProtocolError.message("URL gateway tidak boleh memuat query/fragment")
        }
        var host = otoritas
        var port = 18789
        if otoritas.hasPrefix("[") {
            guard let tutup = otoritas.firstIndex(of: "]") else {
                throw ProtocolError.message("otoritas tidak valid: \(otoritas)")
            }
            host = String(otoritas[...tutup])
            let sisa = String(otoritas[otoritas.index(after: tutup)...])
            if !sisa.isEmpty {
                guard sisa.hasPrefix(":"), let p = Int(sisa.dropFirst()) else {
                    throw ProtocolError.message("otoritas tidak valid: \(otoritas)")
                }
                port = p
            }
        } else if let titikDua = otoritas.lastIndex(of: ":"),
                  let p = Int(otoritas[otoritas.index(after: titikDua)...]),
                  titikDua != otoritas.startIndex {
            host = String(otoritas[..<titikDua])
            port = p
        }
        guard !host.isEmpty else { throw ProtocolError.message("host gateway kosong") }
        guard (1...65535).contains(port) else {
            throw ProtocolError.message("port gateway tidak valid: \(port)")
        }
        let hostPolos = host.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        let hostValid = hostPolos.unicodeScalars.allSatisfy {
            CharacterSet.alphanumerics.contains($0) || "-._:".unicodeScalars.contains($0)
        }
        guard hostValid else {
            throw ProtocolError.message("host gateway tidak valid: \(host)")
        }
        let urlString = "\(secure ? "wss" : "ws")://\(host):\(port)\(path)"
        guard let url = URL(string: urlString) else {
            throw ProtocolError.message("URL tidak valid: \(urlString)")
        }
        return NormalizedURL(
            url: url, secure: secure, host: host,
            plaintextWarning: !secure && !isLoopbackHost(host))
    }

    public static func connectParams(token: String, appVersion: String = "0.1.0")
        -> [String: Any]
    {
        var params: [String: Any] = [
            "minProtocol": version,
            "maxProtocol": version,
            "client": [
                "id": "monclaw-ios", "version": appVersion,
                "platform": "ios", "mode": "ui",
            ],
            "role": "operator",
            "scopes": operatorScopes,
            "caps": [String](),
            "commands": [String](),
            "permissions": [String: Any](),
        ]
        if !token.isEmpty { params["auth"] = ["token": token] }
        return params
    }

    public static func chatSendParams(message: String, idempotencyKey: String)
        -> [String: Any]
    {
        [
            "sessionKey": mainSessionKey,
            "message": message,
            "idempotencyKey": idempotencyKey,
        ]
    }

    /// Event chat -> (state, teks) delta/final/error seperti server.
    public static func chatEventText(payload: [String: Any]?) -> (String, String) {
        guard let payload else { return ("?", "") }
        let state = payload["state"] as? String ?? "?"
        switch state {
        case "delta":
            return (state, payload["deltaText"] as? String ?? "")
        case "error":
            return (state, payload["errorMessage"] as? String ?? "error chat")
        case "final":
            let isi = (payload["message"] as? [String: Any])?["content"]
            if let teks = isi as? String { return (state, teks) }
            if let bagian = isi as? [[String: Any]] {
                return (state, bagian.compactMap { $0["text"] as? String }.joined())
            }
            return (state, "")
        default:
            return (state, "")
        }
    }

    public static func frameError(_ frame: [String: Any]) -> String {
        let error = frame["error"] as? [String: Any]
        let pesan = error?["message"] as? String ?? "error gateway"
        if let kode = (error?["details"] as? [String: Any])?["code"] as? String {
            return "\(pesan) [\(kode)]"
        }
        return pesan
    }

    public static func backoffMs(attempt: Int, jitterMs: Int = 0) -> Int {
        min(500 << min(max(attempt, 0), 6), 30_000) + min(max(jitterMs, 0), 250)
    }
}
