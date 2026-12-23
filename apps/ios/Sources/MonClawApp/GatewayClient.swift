import Foundation

/// Klien scaffolding protokol gateway MonClaw v4 di atas
/// `URLSessionWebSocketTask`. Bentuk frame sama dengan
/// `apps/shared/monclaw-client`. BELUM PERNAH DIKOMPILASI
/// (dibuat di VM Linux tanpa Xcode).
///
/// Alur: tunggu event `connect.challenge` -> kirim `req connect` ->
/// terima `hello-ok` -> `req`/`res` berkorelasi id + event `chat`.
/// Token hanya di memori; implementasi penuh wajib Keychain.
@MainActor
final class GatewayClient: ObservableObject {
    @Published private(set) var logLines: [String] = []
    @Published private(set) var connected = false

    private var task: URLSessionWebSocketTask?
    private var nextId = 1
    private var pending: [String: (Result<[String: Any], Error>) -> Void] = [:]
    private var authToken: String = ""

    func connect(urlString: String, token: String) {
        guard let url = URL(string: urlString) else {
            log("URL tidak valid: \(urlString)")
            return
        }
        authToken = token
        task?.cancel(with: .normalClosure, reason: nil)
        pending.removeAll()
        connected = false
        log("menghubungkan ke \(urlString) ...")
        let task = URLSession.shared.webSocketTask(with: url)
        self.task = task
        task.resume()
        receiveLoop()
    }

    func disconnect() {
        task?.cancel(with: .normalClosure, reason: nil)
        task = nil
        connected = false
    }

    func health() {
        request(method: "health", params: [:]) { [weak self] result in
            self?.log("health: \(String(describing: result))")
        }
    }

    func chatSend(message: String) {
        request(method: "chat.send", params: [
            "sessionKey": "agent:main:main",
            "message": message,
            "idempotencyKey": "ios-\(Int(Date().timeIntervalSince1970 * 1000))-\(nextId)",
        ]) { [weak self] result in
            self?.log("chat.send: \(String(describing: result))")
        }
    }

    // MARK: - Protokol

    private func request(
        method: String,
        params: [String: Any],
        completion: @escaping (Result<[String: Any], Error>) -> Void
    ) {
        guard let task else {
            completion(.failure(GatewayError.message("belum terhubung")))
            return
        }
        let id = "req-\(nextId)"
        nextId += 1
        pending[id] = completion
        let frame: [String: Any] = ["type": "req", "id": id, "method": method, "params": params]
        guard let data = try? JSONSerialization.data(withJSONObject: frame),
              let text = String(data: data, encoding: .utf8) else {
            pending[id] = nil
            completion(.failure(GatewayError.message("gagal menyusun frame \(method)")))
            return
        }
        task.send(.string(text)) { [weak self] error in
            if let error {
                Task { @MainActor in
                    self?.pending[id] = nil
                    completion(.failure(error))
                }
            }
        }
    }

    private func receiveLoop() {
        task?.receive { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                switch result {
                case .failure(let error):
                    self.log("WebSocket gagal: \(error.localizedDescription)")
                    self.connected = false
                case .success(let message):
                    if case .string(let text) = message {
                        self.handle(text: text)
                    }
                    self.receiveLoop()
                }
            }
        }
    }

    private func handle(text: String) {
        guard let data = text.data(using: .utf8),
              let frame = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else {
            log("frame bukan JSON")
            return
        }
        switch frame["type"] as? String {
        case "event" where frame["event"] as? String == "connect.challenge":
            var params: [String: Any] = [
                "minProtocol": 4,
                "maxProtocol": 4,
                "client": [
                    "id": "monclaw-ios", "version": "0.1.0",
                    "platform": "ios", "mode": "ui",
                ],
                "role": "operator",
                "scopes": ["operator.read", "operator.write",
                           "operator.sessions.read", "operator.sessions.write"],
                "caps": [String](),
                "commands": [String](),
                "permissions": [String: Any](),
            ]
            if !authToken.isEmpty {
                params["auth"] = ["token": authToken]
            }
            request(method: "connect", params: params) { [weak self] result in
                switch result {
                case .success(let hello):
                    self?.connected = true
                    self?.log("terhubung: hello-ok protocol=\(hello["protocol"] ?? "?")")
                case .failure(let error):
                    self?.log("connect ditolak: \(error.localizedDescription)")
                }
            }
        case "res":
            guard let id = frame["id"] as? String, let completion = pending.removeValue(forKey: id)
            else { return }
            if frame["ok"] as? Bool == true {
                completion(.success(frame["payload"] as? [String: Any] ?? [:]))
            } else {
                let error = frame["error"] as? [String: Any]
                let pesan = error?["message"] as? String ?? "error gateway"
                completion(.failure(GatewayError.message(pesan)))
            }
        case "event":
            log("event \(frame["event"] as? String ?? "?"): \(frame["payload"] ?? "")")
        default:
            log("frame tak dikenal: \(text.prefix(120))")
        }
    }

    private func log(_ baris: String) {
        logLines.append(baris)
    }
}

enum GatewayError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self {
        case .message(let pesan): return pesan
        }
    }
}
