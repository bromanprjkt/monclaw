import Foundation
#if canImport(MonClawProtocol)
import MonClawProtocol
#endif

/// Klien scaffolding protokol gateway MonClaw v4 di atas
/// `URLSessionWebSocketTask`. Bentuk frame di `GatewayProtocol`
/// (cerminan `apps/shared/monclaw-client`). BELUM PERNAH
/// DIKOMPILASI (dibuat di VM Linux tanpa Xcode).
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
        let tujuan: GatewayProtocol.NormalizedURL
        do {
            tujuan = try GatewayProtocol.normalizeURL(urlString)
        } catch {
            log("URL tidak valid: \(error.localizedDescription)")
            return
        }
        if tujuan.plaintextWarning {
            log("PERINGATAN: ws:// non-loopback, token/pesan plaintext. Pakai wss:// untuk remote.")
        }
        authToken = token
        task?.cancel(with: .normalClosure, reason: nil)
        failAllPending("koneksi diganti")
        connected = false
        log("menghubungkan ke \(tujuan.url.absoluteString) ...")
        let task = URLSession.shared.webSocketTask(with: tujuan.url)
        self.task = task
        task.resume()
        receiveLoop(task: task)
    }

    func disconnect() {
        task?.cancel(with: .normalClosure, reason: nil)
        task = nil
        authToken = ""
        failAllPending("koneksi diputus")
        connected = false
    }

    func health() {
        request(method: "health", params: [:]) { [weak self] result in
            switch result {
            case .success(let h):
                self?.log("health ok=\(h["ok"] ?? "?")")
            case .failure(let error):
                self?.log("health gagal: \(error.localizedDescription)")
            }
        }
    }

    func chatSend(message: String) {
        request(method: "chat.send", params: GatewayProtocol.chatSendParams(
            message: message,
            idempotencyKey: "ios-\(Int(Date().timeIntervalSince1970 * 1000))-\(nextId)"
        )) { [weak self] result in
            switch result {
            case .success(let r):
                self?.log("chat.send diterima runId=\(r["runId"] ?? "?")")
            case .failure(let error):
                self?.log("chat.send gagal: \(error.localizedDescription)")
            }
        }
    }

    // MARK: - Protokol

    private func failAllPending(_ alasan: String) {
        let menunggu = pending
        pending.removeAll()
        for (_, completion) in menunggu {
            completion(.failure(GatewayError.message(alasan)))
        }
    }

    private func request(
        method: String,
        params: [String: Any],
        completion: @escaping (Result<[String: Any], Error>) -> Void
    ) {
        guard let task else {
            completion(.failure(GatewayError.message("belum terhubung")))
            return
        }
        if method != "connect", !connected {
            completion(.failure(GatewayError.message("belum hello-ok")))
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
                    guard let self, let menunggu = self.pending.removeValue(forKey: id)
                    else { return }
                    menunggu(.failure(error))
                }
            }
        }
    }

    private func receiveLoop(task: URLSessionWebSocketTask) {
        task.receive { [weak self] result in
            Task { @MainActor in
                guard let self, self.task === task else { return }
                switch result {
                case .failure(let error):
                    self.log("WebSocket gagal: \(error.localizedDescription)")
                    self.connected = false
                    self.task = nil
                    self.failAllPending("koneksi gagal")
                case .success(let message):
                    if case .string(let text) = message {
                        self.handle(text: text)
                    }
                    if self.task === task {
                        self.receiveLoop(task: task)
                    }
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
            request(
                method: "connect",
                params: GatewayProtocol.connectParams(token: authToken)
            ) { [weak self] result in
                switch result {
                case .success(let hello) where hello["type"] as? String == "hello-ok":
                    self?.connected = true
                    let metode = (hello["features"] as? [String: Any])?["methods"]
                        as? [Any]
                    self?.log("terhubung: hello-ok protocol=\(hello["protocol"] ?? "?") "
                        + "metode=\(metode?.count ?? 0)")
                case .success:
                    self?.log("connect dibalas bukan hello-ok")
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
                completion(.failure(GatewayError.message(
                    GatewayProtocol.frameError(frame))))
            }
        case "event" where frame["event"] as? String == "chat":
            let (state, teks) = GatewayProtocol.chatEventText(
                payload: frame["payload"] as? [String: Any])
            log("chat \(state): \(teks)")
        case "event" where frame["event"] as? String == "tick":
            break
        case "event":
            log("event \(frame["event"] as? String ?? "?")")
        default:
            log("frame tak dikenal: \(text.prefix(120))")
        }
    }

    private func log(_ baris: String) {
        logLines.append(baris)
        if logLines.count > 500 {
            logLines.removeFirst(logLines.count - 500)
        }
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
