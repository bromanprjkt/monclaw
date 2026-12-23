import SwiftUI

/// Layar scaffolding MonClaw iOS: URL + token, hubungkan, health,
/// kirim pesan, log. BELUM PERNAH DIKOMPILASI (tanpa Xcode di VM ini).
@main
struct MonClawApp: App {
    var body: some Scene {
        WindowGroup {
            ContentView()
        }
    }
}

struct ContentView: View {
    @StateObject private var client = GatewayClient()
    // Simulator: 127.0.0.1 = host. Perangkat fisik: alamat LAN gateway.
    @State private var url = "ws://127.0.0.1:18789/"
    @State private var token = ""
    @State private var message = ""

    var body: some View {
        NavigationStack {
            Form {
                Section("Gateway") {
                    TextField("URL gateway", text: $url)
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.URL)
                        #endif
                    SecureField("Token (kosong bila tanpa auth)", text: $token)
                    Button(client.connected ? "Hubungkan ulang" : "Hubungkan") {
                        client.connect(urlString: url, token: token)
                    }
                    Button("Putuskan") { client.disconnect() }
                        .disabled(!client.connected)
                    Button("Cek health") { client.health() }
                        .disabled(!client.connected)
                }
                Section("Pesan") {
                    TextField("Pesan ke agen", text: $message, axis: .vertical)
                    Button("Kirim chat.send") {
                        let pesan = message.trimmingCharacters(in: .whitespacesAndNewlines)
                        if !pesan.isEmpty { client.chatSend(message: pesan) }
                    }
                    .disabled(!client.connected)
                }
                Section("Log") {
                    ForEach(Array(client.logLines.enumerated()), id: \.offset) { _, baris in
                        Text(baris).font(.footnote.monospaced())
                    }
                }
            }
            .navigationTitle("MonClaw")
        }
    }
}
