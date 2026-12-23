//! Kompatibilitas protokol gateway TypeScript (Control UI) di atas WebSocket.
//!
//! Acuan TS (~/workspace/monclaw):
//! - packages/gateway-protocol/src/version.ts: PROTOCOL_VERSION = 4,
//!   MIN_CLIENT_PROTOCOL_VERSION = 4.
//! - packages/gateway-protocol/src/schema/frames.ts: frame req/res/event,
//!   ConnectParams, HelloOk (type "hello-ok", protocol, server, features,
//!   snapshot, auth, policy).
//! - src/gateway/server/connection.ts: server mengirim event
//!   "connect.challenge" {nonce, ts, capabilities} segera setelah upgrade.
//! - src/gateway/server/ws-connection/message-handler.ts: frame pertama
//!   wajib req method "connect"; selain itu res INVALID_REQUEST lalu
//!   close 1008. Sukses connect dibalas res ok dengan payload hello-ok.
//! - connect-auth.ts: token di params.auth.token; gagal auth -> res
//!   INVALID_REQUEST + details {code: AUTH_TOKEN_MISSING|AUTH_TOKEN_MISMATCH,
//!   authReason: token_missing|token_mismatch} lalu close 1008.
//! - schema/logs-chat.ts: chat.send {sessionKey, message, idempotencyKey}
//!   dibalas {runId, status:"started"}; streaming lewat event "chat"
//!   {runId, sessionKey, seq, state:"delta"|"final"|"error", deltaText,
//!   message}. chat.abort dibalas {ok:true, aborted, runIds}.
//! - server-methods.ts: metode tak dikenal -> INVALID_REQUEST
//!   "unknown method: <nama>".
//!
//! - Tanda tangan nonce perangkat (params.device.signature)
//!   diverifikasi kriptografis Ed25519 murni (ed25519.rs): deviceId
//!   wajib = SHA-256 raw publicKey, signedAt dalam skew 2 menit,
//!   nonce wajib sama dengan connect.challenge, payload v3 (fallback
//!   v2) persis TS. Perangkat dengan tanda tangan tidak sah ditolak
//!   sebelum keputusan auth apa pun. Pairing + token perangkat nyata
//!   (registry.rs): perangkat tak dikenal membuat permintaan pairing
//!   dan ditolak PAIRING_REQUIRED sampai operator menyetujui, token
//!   perangkat disimpan sebagai hash SHA-256. auth.password diterima
//!   sebagai alternatif auth.token karena gateway Rust hanya punya
//!   satu rahasia (token_env).
//! - Peran "operator" dan "node" didukung; "worker" ditolak.
//! - chat.abort tidak bisa membatalkan putaran agen yang sedang jalan
//!   (API agen belum punya pembatalan) -> aborted:false.
//! - Metode di luar daftar METODE_DIDUKUNG dibalas "unknown method",
//!   persis perilaku TS untuk metode yang tidak terdaftar.

use crate::methods;
use crate::registry::{base64url, seksi_larik, sha256_hex, Koneksi, Registry};
use monclaw_agent::Agen;
use monclaw_core::{Config, Peran, Sesi};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const VERSI_PROTOKOL: u64 = 4;
pub const TICK_INTERVAL_MS: u64 = 30_000;
pub const MAKS_PAYLOAD: u64 = 25 * 1024 * 1024;
pub const MAKS_BUFFERED: u64 = 50 * 1024 * 1024;
pub const AGEN_BAWAAN: &str = "main";
pub const KUNCI_SESI_UTAMA: &str = "agent:main:main";

/// Metode yang benar-benar ditangani dispatch di bawah. Daftar ini yang
/// diiklankan di hello-ok features.methods — jangan tambah nama di sini
/// tanpa handler, UI memakai daftar ini untuk menggerbangi fitur.
pub const METODE_DIDUKUNG: &[&str] = &[
    "connect",
    "health",
    "status",
    "diagnostics.stability",
    "doctor.memory.status",
    "config.get",
    "config.set",
    "config.patch",
    "config.apply",
    "config.schema",
    "config.schema.lookup",
    "config.openFile",
    "agents.list",
    "agents.create",
    "agents.update",
    "agents.delete",
    "agents.files.list",
    "agents.files.get",
    "agents.files.set",
    "agent.identity.get",
    "gateway.identity.get",
    "models.list",
    "models.authStatus",
    "commands.list",
    "tools.catalog",
    "tools.effective",
    "channels.status",
    "channels.start",
    "channels.stop",
    "channels.logout",
    "channels.pairing.list",
    "channels.pairing.approve",
    "channels.pairing.dismiss",
    "cron.list",
    "cron.listSuspended",
    "cron.status",
    "cron.get",
    "cron.add",
    "cron.update",
    "cron.remove",
    "cron.run",
    "cron.runs",
    "cron.history",
    "node.list",
    "node.describe",
    "node.rename",
    "node.pair.list",
    "node.pair.approve",
    "node.pair.reject",
    "node.pair.remove",
    "node.invoke",
    "node.invoke.result",
    "node.invoke.progress",
    "node.event",
    "node.pending.enqueue",
    "node.pending.pull",
    "node.pending.drain",
    "node.pending.ack",
    "node.pluginTools.update",
    "node.skills.update",
    "device.pair.list",
    "device.pair.approve",
    "device.pair.reject",
    "device.pair.remove",
    "device.pair.rename",
    "device.token.rotate",
    "device.token.revoke",
    "device.pair.setupCode",
    "device.pair.setupStatus",
    "device.pair.code",
    "exec.approvals.get",
    "exec.approvals.set",
    "exec.approvals.node.get",
    "exec.approvals.node.set",
    "exec.approval.list",
    "exec.approval.get",
    "exec.approval.request",
    "exec.approval.resolve",
    "exec.approval.waitDecision",
    "exec.approval.grants.list",
    "exec.approval.grants.revoke",
    "skills.status",
    "logs.tail",
    "usage.status",
    "usage.cost",
    "sessions.usage",
    "sessions.usage.timeseries",
    "sessions.usage.logs",
    "system-presence",
    "presence.query",
    "presence.activity",
    "last-heartbeat",
    "wake",
    "talk.catalog",
    "talk.config",
    "talk.mode",
    "talk.speak",
    "talk.voice.get",
    "talk.voice.set",
    "tts.status",
    "tts.providers",
    "tts.personas",
    "tts.enable",
    "tts.disable",
    "tts.convert",
    "tts.speak",
    "tts.setProvider",
    "tts.setPersona",
    "sessions.list",
    "sessions.get",
    "sessions.resolve",
    "sessions.preview",
    "sessions.describe",
    "sessions.create",
    "sessions.delete",
    "sessions.reset",
    "sessions.patch",
    "sessions.send",
    "sessions.compact",
    "sessions.cleanup",
    "sessions.search",
    "sessions.subscribe",
    "sessions.unsubscribe",
    "sessions.messages.subscribe",
    "sessions.messages.unsubscribe",
    "sessions.abort",
    "sessions.groups.list",
    "sessions.groups.put",
    "sessions.groups.create",
    "sessions.groups.delete",
    "sessions.groups.rename",
    "sessions.groups.update",
    "chat.history",
    "chat.startup",
    "chat.metadata",
    "chat.message.get",
    "chat.inject",
    "chat.send",
    "chat.abort",
    "agents.workspace.get",
    "agents.workspace.list",
    "audit.activity.list",
    "audit.list",
    "audit.run.inspect",
    "backup.recordOutcome",
    "backup.status",
    "board.action",
    "board.data.read",
    "board.event",
    "board.get",
    "board.prompt.authorize",
    "board.update",
    "board.widget.appView",
    "board.widget.grant",
    "board.widget.put",
    "catalog.browse",
    "catalog.searchKeywords",
    "cron.acknowledgeFailure",
    "cron.scratch.get",
    "cron.scratch.set",
    "diagnostics.capabilities",
    "diagnostics.lanes",
    "fs.listDir",
    "gateway.restart.preflight",
    "gateway.suspend.status",
    "hooks.status",
    "mcp.app.callTool",
    "mcp.app.listResourceTemplates",
    "mcp.app.listResources",
    "mcp.app.listTools",
    "mcp.app.modelContext",
    "mcp.app.readResource",
    "mcp.app.removeModelContext",
    "mcp.app.settings",
    "mcp.app.updateModelContext",
    "mcp.app.view",
    "mcp.authLogout",
    "mcp.authStatus",
    "mcp.events.list",
    "memory.get",
    "memory.search",
    "memory.search.owner",
    "memory.status",
    "mentions.dismiss",
    "mentions.list",
    "models.authLogout",
    "plugin.approval.list",
    "plugin.approval.request",
    "plugin.approval.resolve",
    "plugin.approval.waitDecision",
    "plugins.catalog.browse",
    "plugins.catalog.categories",
    "plugins.catalog.get",
    "plugins.controlUi.list",
    "plugins.controlUi.reload",
    "plugins.controlUi.report",
    "plugins.controlUi.status",
    "plugins.credentials.inspect",
    "plugins.inspect",
    "plugins.install",
    "plugins.list",
    "plugins.recipes",
    "plugins.refresh",
    "plugins.reload",
    "plugins.search",
    "plugins.sessionAction",
    "plugins.setEnabled",
    "plugins.skills.read",
    "plugins.uiDescriptors",
    "plugins.uninstall",
    "progressCard.get",
    "progressCard.put",
    "progressCard.refresh",
    "question.get",
    "question.list",
    "question.request",
    "question.resolve",
    "question.waitAnswer",
    "sessions.files.get",
    "sessions.files.list",
    "sessions.files.stat",
    "skills.categories",
    "skills.detail",
    "skills.files.get",
    "skills.search",
    "storage.locations.list",
    "storage.locations.probe",
    "system.info",
    "systems.history",
    "taskSuggestions.accept",
    "taskSuggestions.create",
    "taskSuggestions.dismiss",
    "taskSuggestions.list",
    "themes.get",
    "themes.import",
    "themes.list",
    "themes.set",
    "transcripts.export",
    "transcripts.get",
    "transcripts.list",
    "transcripts.status",
    "users.authConnect.answer",
    "users.authConnect.cancel",
    "users.authConnect.catalog",
    "users.authConnect.start",
    "users.authConnect.status",
    "users.background.get",
    "users.background.remove",
    "users.background.upload",
    "users.channelIdentity",
    "users.create",
    "users.github.authorize.cancel",
    "users.github.authorize.poll",
    "users.github.authorize.start",
    "users.github.disconnect",
    "users.github.publishingPreference",
    "users.github.status",
    "users.linkAuthProfile",
    "users.linkChannelIdentity",
    "users.linkEmail",
    "users.list",
    "users.listAuthLinks",
    "users.listChannelIdentities",
    "users.listModelAccounts",
    "users.mentionable",
    "users.merge",
    "users.personalFile.get",
    "users.personalFile.set",
    "users.prefs.get",
    "users.prefs.set",
    "users.selectModelAccount",
    "users.self",
    "users.setAvatar",
    "users.setDisplayName",
    "users.setRole",
    "users.unlinkAuthProfile",
    "users.unlinkChannelIdentity",
    "voicewake.get",
    "voicewake.routing.get",
    "voicewake.set",
    "wizard.cancel",
    "wizard.next",
    "wizard.start",
    "wizard.status",
    "workboard.boards.archive",
    "workboard.boards.delete",
    "workboard.boards.list",
    "workboard.boards.upsert",
    "workboard.cards.archive",
    "workboard.cards.block",
    "workboard.cards.bulk",
    "workboard.cards.captureSession",
    "workboard.cards.claim",
    "workboard.cards.comment",
    "workboard.cards.complete",
    "workboard.cards.create",
    "workboard.cards.delete",
    "workboard.cards.diagnostics",
    "workboard.cards.export",
    "workboard.cards.heartbeat",
    "workboard.cards.link",
    "workboard.cards.linkDependency",
    "workboard.cards.list",
    "workboard.cards.move",
    "workboard.cards.promote",
    "workboard.cards.release",
    "workboard.cards.stats",
    "workboard.cards.unblock",
    "workboard.cards.update",
    "monclaw.chat",
    "monclaw.chat.history",
    "monclaw.changes.list",
    "monclaw.approval.list",
    "monclaw.setup.detect",
    "monclaw.setup.activate",
    "monclaw.setup.activate.start",
    "monclaw.setup.auth.start",
    "monclaw.setup.prepare.start",
    "talk.client.create",
    "talk.client.transcript",
    "talk.client.close",
    "talk.client.toolCall",
    "talk.client.steer",
    "talk.session.create",
    "talk.session.appendAudio",
    "talk.session.cancelOutput",
    "talk.session.acknowledgeMark",
    "talk.session.submitToolResult",
    "talk.session.steer",
    "talk.session.close",
    "tools.invoke",
    "environments.list",
    "environments.status",
    "worktrees.list",
    "worktrees.branches",
    "worktrees.create",
    "worktrees.remove",
    "worktrees.restore",
    "worktrees.gc",
    "sessions.files.download",
    "sessions.files.set",
    "sessions.files.reveal",
    "artifacts.list",
    "artifacts.get",
    "artifacts.download",
    "skills.library.list",
    "skills.library.read",
    "skills.library.save",
    "skills.library.mutate",
    "skills.library.activate",
    "skills.library.import",
    "skills.library.upload",
    "skills.securityVerdicts",
    "skills.skillCard",
    "skills.bins",
    "skills.upload.begin",
    "skills.upload.chunk",
    "skills.upload.commit",
    "skills.install",
    "skills.update",
    "skills.curator.status",
    "skills.curator.pin",
    "skills.curator.unpin",
    "skills.curator.restore",
    "skills.proposals.list",
    "skills.proposals.inspect",
    "skills.proposals.historyStatus",
    "skills.proposals.historyScan",
    "skills.proposals.create",
    "skills.proposals.update",
    "skills.proposals.revise",
    "skills.proposals.requestRevision",
    "skills.proposals.apply",
    "skills.proposals.reject",
    "skills.proposals.quarantine",
    "update.status",
    "update.run",
    "secrets.reload",
    "secrets.resolve",
    "sessions.viewers.set",
    "sessions.branches.list",
    "sessions.branches.switch",
    "sessions.rewind",
    "sessions.fork",
    "sessions.goal.update",
    "sessions.goal.clear",
    "sessions.pluginPatch",
    "sessions.groups.defaults",
    "set-heartbeats",
    "node.pluginSurface.refresh",
    "node.runnerInventory.update",
    "gateway.restart.request",
    "system-event",
    "message.action",
    "conversations.send",
    "conversations.turn",
    "conversations.turn.cancel",
    "send",
    "agent",
    "agent.wait",
    "terminal.open",
    "terminal.input",
    "terminal.resize",
    "terminal.close",
    "assistant.media.get",
    "poll",
    "sessions.steer",
    "push.test",
    "attach.grant",
    "attach.revoke",
    "push.web.vapidPublicKey",
    "push.web.subscribe",
    "push.web.unsubscribe",
    "push.web.test",
    "push.web.preferences.get",
    "push.web.preferences.set",
    "nativeHook.invoke",
    "web.login.start",
    "web.login.wait",
    "terminal.attach",
    "terminal.list",
    "controlUi.githubPreview",
    "controlUi.sessionPullRequests.subscribe",
    "controlUi.sessionPreview",
    "gateway.suspend.prepare",
    "gateway.suspend.resume",
    "chat.toolTitles",
    "sessions.diff",
    "monclaw.setup.verify",
    "environments.create",
    "environments.destroy",
    "sessions.catalog.list",
    "sessions.catalog.read",
    "terminal.upload",
    "sessions.catalog.continue",
    "sessions.catalog.archive",
    "approval.get",
    "approval.resolve",
    "sessions.dispatch",
    "sessions.reclaim",
    "models.probe",
    "migrations.memory.plan",
    "migrations.memory.apply",
    "ui.command",
    "approval.history",
    "plugin.surface.refresh",
    "conversations.list",
    "session.discussion.info",
    "session.discussion.open",
    "sessions.observer.visibility",
    "session.visibility.set",
    "session.members.list",
    "session.members.add",
    "session.members.remove",
    "session.suggestions.add",
    "session.suggestions.list",
    "session.suggestions.resolve",
    "session.reactions.set",
    "session.reactions.list",
    "session.typing",
    "sessions.companion.ask",
    "sessions.companion.state",
    "sessions.companion.reset",
    "skills.proposals.events.list",
    "skills.proposals.evaluate",
    "sessions.patchMany",
    "update.hold",
    "sessions.catalog.startTerminal",
    "worker.desktop.observe",
    "projects.list",
    "projects.register",
    "projects.remove",
    "worker.desktop.launch",
    "secrets.store.list",
    "secrets.store.set",
    "secrets.store.delete",
    "projects.add",
    "projects.searchRemote",
    "desktop.observe",
    "desktop.launch",
    "device.scopes.requestUpgrade",
    "device.scopes.waitUpgrade",
    "portal.list",
    "portal.open",
    "portal.close",
    "sessions.move",
    "sessions.assignOwner",
    "tools.github.status",
    "tools.github.configure",
    "tools.github.authorize.start",
    "tools.github.authorize.poll",
    "tools.github.authorize.cancel",
    "sessions.github.publish",
    "factory.githubPublication.redeem",
    "session.members.listEvidence",
    "sessions.github.options",
    "sessions.github.status",
    "sessions.github.confirm",
    "sessions.title.prepare",
    "models.authOrderSet",
    "canvas.document.view",
    "update.runs.get",
    "update.runs.list",
    "gateway.suspend.handoff",
    "update.report",
    "session.publicShare.set",
    "environments.prepare",
    "models.authRefresh",
    "models.authLogin",
    "models.authSetApiKey",
    "sessions.storage.status",
    "sessions.storage.run",
    "canvas.document.preview",
    "computer.status",
    "computer.invoke",
    "sessions.activitySummary.ensure",
    "controlUi.sessionPullRequests.checks",
    "diagnostics.cpuProfile",
    "talk.voice.complete",
    "diagnostics.heapProfile",
    "desktop.release",
    "mcp.authLogin",
    "environments.session.status",
    "environments.session.create",
    "environments.session.destroy",
    "environments.session.exec",
    "sessions.setInvolvement",
    "transcripts.summarize",
    "controlUi.linkPreview",
    "controlUi.githubDetail",
    "webSearch.status",
    "webSearch.test",
    "sessions.providerReview.continue",
    "portal.session.list",
    "portal.session.open",
    "portal.session.close",
    "gateway.stop.request",
    "diagnostics.heapSnapshot",
    "sessions.catalog.import",
    "mcp.app.onboard",
    "mcp.app.discover",
    "mcp.app.launch",
    "mcp.app.mention",
    "mcp.app.formResource",
    "mcp.app.writeResource",
    "mcp.app.subscribeResource",
    "mcp.app.unsubscribeResource",
    "mcp.app.openFile",
    "sessions.files.assets",
    "templates.catalog.search",
    "templates.catalog.detail",
    "templates.catalog.preview",
    "templates.drafts.create",
    "templates.drafts.read",
    "templates.drafts.save",
    "templates.drafts.review",
    "templates.drafts.signIn",
    "templates.drafts.publish",
    "templates.add.plan",
    "templates.add.apply",
    "worktrees.recoverFile",
    "worktrees.recoverRemoval",
    "worktrees.retireSnapshot",
    "sessions.processes.list",
    "sessions.processes.stop",
    "secrets.store.import",
    "secrets.store.allowedHosts",
    "debugProxy.capture",
    "monclaw.setup.auto",
    "environments.adoptSuggestedProfile",
    "ui.command.result",
    "projects.checkoutOptions",
    "chat.predict",
    "tools.github.read",
    "tools.github.search",
    "monclaw.setup.runtime.start",
    "sessions.github.action",
    "update.handoffSentinel",
    "agents.avatar.generate",
    "exec.approvals.native.commit",
    "chat.pendingInputs.dismiss",
    "update.recovery.cleanup",
    "cron.bind",
    "talk.client.say",
    "sessions.github.readiness",
    "sessions.files.preview",
    "sessions.files.preview.release",
    "sessions.catalog.resolve",
    "monclawId.status",
    "monclawId.people",
    "monclawId.authority",
    "monclawId.account",
    "monclawId.membership",
    "monclawId.enrollment.pending",
    "monclawId.enrollment.approve",
    "monclawId.formerPeople",
    "monclawId.reset",
    "chat.steerNow",
    "toolUsage.status",
    "toolUsage.import",
    "toolUsage.reset",
    "sessions.steerTarget",
    "sessions.steerActive",
    "monclaw.setup.options",
    "projects.moveSessionOptions",
    "projects.moveSession",
    "projects.rename",
    "sessions.catalog.route",
    "session.members.setAccess",
    "chat.pendingInputs.own",
    "models.authProfileRename",
    "templates.add.status",
    "worktrees.sessionOwners",
    "chat.videoUpload",
    "talk.dictation.recovery",
    "sessions.trajectoryArchive.status",
    "sessions.trajectoryArchive.ack",
    "monclaw.setup.welcome",
    "monclaw.setup.welcome.start",
    "templates.scripts.list",
    "templates.scripts.review",
    "templates.scripts.enable",
    "session.members.revokeToolGrant",
    "cron.reauthorize",
];

/// Event yang benar-benar bisa dikirim server ini.
pub const EVENT_DIDUKUNG: &[&str] = &[
    "connect.challenge",
    "chat",
    "sessions.changed",
    "tick",
    "health",
    "presence",
    "shutdown",
    "device.pair.requested",
    "device.pair.resolved",
    "exec.approval.requested",
    "exec.approval.resolved",
    "node.invoke.request",
    "node.invoke.progress",
    "node.pending",
    "node.event",
    "cron",
    "board.changed",
    "question.requested",
    "question.resolved",
    "users.prefs.changed",
];

const SCOPE_OPERATOR: &[&str] = &[
    "operator.admin",
    "operator.read",
    "operator.write",
    "operator.cron",
    "operator.sessions.read",
    "operator.session-share.read",
    "operator.session-share.steer",
    "operator.sessions.write",
    "operator.approvals",
    "operator.questions",
    "operator.pairing",
    "operator.talk",
    "operator.talk.secrets",
];

/// Scope minimum per metode (mengikuti core-descriptors.ts TS secara garis
/// besar). operator.admin selalu lolos.
fn scope_wajib(metode: &str) -> Option<&'static str> {
    Some(match metode {
        "health" | "status" | "diagnostics.stability" | "doctor.memory.status"
        | "config.get" | "config.schema" | "config.schema.lookup"
        | "agents.list" | "agents.files.list" | "agents.files.get"
        | "agent.identity.get" | "gateway.identity.get" | "models.list"
        | "models.authStatus" | "commands.list" | "tools.catalog"
        | "tools.effective" | "channels.status" | "logs.tail"
        | "usage.status" | "usage.cost" | "sessions.usage"
        | "sessions.usage.timeseries" | "sessions.usage.logs"
        | "system-presence" | "presence.query" | "last-heartbeat"
        | "talk.catalog" | "talk.config" | "skills.status" | "tts.status"
        | "tts.providers" | "tts.personas" | "node.list" | "node.describe"
        | "cron.get" | "cron.runs" | "cron.history" => "operator.read",
        "cron.list" | "cron.listSuspended" | "cron.status" => "operator.cron",
        "node.pair.list" | "node.pair.approve" | "node.pair.reject"
        | "node.pair.remove" | "node.rename" | "device.pair.list"
        | "device.pair.approve" | "device.pair.reject" | "device.pair.remove"
        | "device.pair.rename" | "device.token.rotate"
        | "device.token.revoke" | "channels.pairing.list"
        | "channels.pairing.approve" | "channels.pairing.dismiss"
            => "operator.pairing",
        "exec.approvals.get" | "exec.approvals.set"
        | "exec.approvals.node.get" | "exec.approvals.node.set"
        | "config.set" | "config.patch" | "config.apply" | "config.openFile"
        | "agents.create" | "agents.update" | "agents.delete"
        | "agents.files.set" | "channels.start" | "channels.stop"
        | "channels.logout" | "cron.add" | "cron.update" | "cron.remove"
        | "cron.run" | "device.pair.setupCode" | "device.pair.setupStatus"
        | "device.pair.code" => "operator.admin",
        "exec.approval.list" | "exec.approval.get" | "exec.approval.request"
        | "exec.approval.resolve" | "exec.approval.waitDecision"
        | "exec.approval.grants.list" | "exec.approval.grants.revoke"
            => "operator.approvals",
        "talk.mode" | "talk.speak" | "talk.voice.get" | "talk.voice.set"
            => "operator.talk",
        "sessions.list" | "sessions.get" | "sessions.resolve"
        | "sessions.preview" | "sessions.describe" | "sessions.search"
        | "sessions.subscribe" | "sessions.unsubscribe"
        | "sessions.messages.subscribe" | "sessions.messages.unsubscribe"
        | "sessions.groups.list" | "chat.history" | "chat.startup"
        | "chat.metadata" | "chat.message.get" | "presence.activity"
            => "operator.sessions.read",
        "sessions.create" | "sessions.delete" | "sessions.reset"
        | "sessions.abort" | "sessions.patch" | "sessions.send"
        | "sessions.compact" | "sessions.cleanup"
        | "sessions.groups.put" | "sessions.groups.create"
        | "sessions.groups.delete" | "sessions.groups.rename"
        | "sessions.groups.update" | "chat.send" | "chat.abort"
        | "chat.inject" | "wake" | "node.invoke" | "node.pending.enqueue"
        | "tts.enable" | "tts.disable" | "tts.convert" | "tts.speak"
        | "tts.setProvider" | "tts.setPersona" => "operator.write",
        "agents.workspace.get" | "agents.workspace.list" | "audit.activity.list" | "audit.list" | "audit.run.inspect" | "backup.status" | "board.data.read" | "board.get" | "board.prompt.authorize" | "board.widget.appView" | "catalog.browse" | "catalog.searchKeywords" | "cron.acknowledgeFailure" | "diagnostics.capabilities" | "diagnostics.lanes" | "gateway.restart.preflight" | "gateway.suspend.status" | "hooks.status" | "mcp.app.listResourceTemplates" | "mcp.app.listResources" | "mcp.app.listTools" | "mcp.app.modelContext" | "mcp.app.readResource" | "mcp.app.view" | "mcp.authStatus" | "mcp.events.list" | "memory.get" | "memory.search" | "memory.status" | "mentions.dismiss" | "mentions.list" | "plugins.catalog.browse" | "plugins.catalog.categories" | "plugins.catalog.get" | "plugins.controlUi.list" | "plugins.controlUi.report" | "plugins.inspect" | "plugins.list" | "plugins.recipes" | "plugins.search" | "plugins.skills.read" | "plugins.uiDescriptors" | "progressCard.get" | "sessions.files.get" | "sessions.files.list" | "sessions.files.stat" | "skills.categories" | "skills.detail" | "skills.files.get" | "skills.search" | "storage.locations.list" | "storage.locations.probe" | "system.info" | "systems.history" | "taskSuggestions.list" | "themes.get" | "themes.list" | "transcripts.export" | "transcripts.get" | "transcripts.list" | "transcripts.status" | "users.background.get" | "users.github.authorize.cancel" | "users.github.authorize.poll" | "users.github.authorize.start" | "users.github.disconnect" | "users.github.publishingPreference" | "users.github.status" | "users.list" | "users.listAuthLinks" | "users.listModelAccounts" | "users.mentionable" | "users.personalFile.get" | "users.personalFile.set" | "users.prefs.get" | "users.prefs.set" | "users.self" | "users.setAvatar" | "users.setDisplayName" | "voicewake.get" | "voicewake.routing.get" | "workboard.boards.list" | "workboard.cards.diagnostics" | "workboard.cards.export" | "workboard.cards.list" | "workboard.cards.stats" => "operator.read",
        "board.action" | "board.event" | "board.update" | "board.widget.put" | "fs.listDir" | "mcp.app.callTool" | "mcp.app.removeModelContext" | "mcp.app.settings" | "mcp.app.updateModelContext" | "plugins.sessionAction" | "progressCard.put" | "progressCard.refresh" | "taskSuggestions.create" | "taskSuggestions.dismiss" | "themes.import" | "themes.set" | "users.authConnect.answer" | "users.authConnect.cancel" | "users.authConnect.catalog" | "users.authConnect.start" | "users.authConnect.status" | "users.background.remove" | "users.background.upload" | "users.selectModelAccount" | "users.unlinkAuthProfile" | "voicewake.set" | "workboard.boards.archive" | "workboard.boards.delete" | "workboard.boards.upsert" | "workboard.cards.archive" | "workboard.cards.block" | "workboard.cards.bulk" | "workboard.cards.captureSession" | "workboard.cards.claim" | "workboard.cards.comment" | "workboard.cards.complete" | "workboard.cards.create" | "workboard.cards.delete" | "workboard.cards.heartbeat" | "workboard.cards.link" | "workboard.cards.linkDependency" | "workboard.cards.move" | "workboard.cards.promote" | "workboard.cards.release" | "workboard.cards.unblock" | "workboard.cards.update" => "operator.write",
        "backup.recordOutcome" | "cron.scratch.get" | "cron.scratch.set" | "mcp.authLogout" | "memory.search.owner" | "models.authLogout" | "plugins.controlUi.reload" | "plugins.controlUi.status" | "plugins.credentials.inspect" | "plugins.install" | "plugins.refresh" | "plugins.reload" | "plugins.setEnabled" | "plugins.uninstall" | "taskSuggestions.accept" | "users.create" | "users.linkAuthProfile" | "users.linkChannelIdentity" | "users.linkEmail" | "users.listChannelIdentities" | "users.merge" | "users.setRole" | "users.unlinkChannelIdentity" | "wizard.cancel" | "wizard.next" | "wizard.start" | "wizard.status" => "operator.admin",
        "board.widget.grant" | "plugin.approval.list" | "plugin.approval.request" | "plugin.approval.resolve" | "plugin.approval.waitDecision" => "operator.approvals",
        "question.get" | "question.list" | "question.request" | "question.resolve" | "question.waitAnswer" => "operator.questions",
        "users.channelIdentity" => "operator.sessions.read",
        "monclaw.chat" | "monclaw.chat.history" | "monclaw.changes.list" | "monclaw.setup.detect" | "monclaw.setup.activate" | "monclaw.setup.activate.start" | "monclaw.setup.auth.start" | "monclaw.setup.prepare.start" | "worktrees.remove" | "worktrees.restore" | "worktrees.gc" | "sessions.files.set" | "sessions.files.reveal" | "skills.upload.begin" | "skills.upload.chunk" | "skills.upload.commit" | "skills.install" | "skills.update" | "skills.curator.pin" | "skills.curator.unpin" | "skills.curator.restore" | "skills.proposals.historyScan" | "skills.proposals.create" | "skills.proposals.update" | "skills.proposals.revise" | "skills.proposals.requestRevision" | "skills.proposals.apply" | "skills.proposals.reject" | "skills.proposals.quarantine" | "update.status" | "update.run" | "secrets.reload" | "secrets.resolve" | "sessions.branches.switch" | "sessions.rewind" | "sessions.pluginPatch" | "set-heartbeats" | "gateway.restart.request" | "system-event" | "conversations.send" | "conversations.turn" | "conversations.turn.cancel" | "terminal.open" | "terminal.input" | "terminal.resize" | "terminal.close" | "attach.grant" | "attach.revoke" | "nativeHook.invoke" | "web.login.start" | "web.login.wait" | "terminal.attach" | "terminal.list" | "gateway.suspend.prepare" | "gateway.suspend.resume" | "monclaw.setup.verify" | "environments.create" | "environments.destroy" | "terminal.upload" | "models.probe" | "migrations.memory.plan" | "migrations.memory.apply" | "conversations.list" | "skills.proposals.evaluate" | "update.hold" | "sessions.catalog.startTerminal" | "worker.desktop.observe" | "projects.register" | "projects.remove" | "worker.desktop.launch" | "secrets.store.list" | "secrets.store.set" | "secrets.store.delete" | "desktop.observe" | "desktop.launch" | "tools.github.configure" | "tools.github.authorize.start" | "tools.github.authorize.poll" | "tools.github.authorize.cancel" | "factory.githubPublication.redeem" | "models.authOrderSet" | "update.runs.get" | "update.runs.list" | "gateway.suspend.handoff" | "update.report" | "environments.prepare" | "models.authRefresh" | "models.authLogin" | "models.authSetApiKey" | "sessions.storage.status" | "sessions.storage.run" | "diagnostics.cpuProfile" | "diagnostics.heapProfile" | "desktop.release" | "mcp.authLogin" | "environments.session.create" | "environments.session.destroy" | "environments.session.exec" | "webSearch.test" | "gateway.stop.request" | "diagnostics.heapSnapshot" | "templates.drafts.create" | "templates.drafts.read" | "templates.drafts.save" | "templates.drafts.review" | "templates.drafts.signIn" | "templates.drafts.publish" | "templates.add.apply" | "worktrees.recoverFile" | "worktrees.recoverRemoval" | "worktrees.retireSnapshot" | "secrets.store.import" | "secrets.store.allowedHosts" | "debugProxy.capture" | "monclaw.setup.auto" | "environments.adoptSuggestedProfile" | "monclaw.setup.runtime.start" | "update.handoffSentinel" | "agents.avatar.generate" | "exec.approvals.native.commit" | "update.recovery.cleanup" | "cron.bind" | "monclawId.people" | "monclawId.authority" | "monclawId.formerPeople" | "monclawId.reset" | "toolUsage.status" | "toolUsage.import" | "toolUsage.reset" | "monclaw.setup.options" | "projects.rename" | "models.authProfileRename" | "templates.add.status" | "sessions.trajectoryArchive.status" | "sessions.trajectoryArchive.ack" | "monclaw.setup.welcome" | "templates.scripts.list" | "templates.scripts.review" | "templates.scripts.enable" => "operator.admin",
        "monclaw.approval.list" | "approval.get" | "approval.resolve" | "approval.history" => "operator.approvals",
        "talk.client.create" | "talk.client.transcript" | "talk.client.close" | "talk.client.toolCall" | "talk.client.steer" | "talk.session.create" | "talk.session.appendAudio" | "talk.session.cancelOutput" | "talk.session.acknowledgeMark" | "talk.session.submitToolResult" | "talk.session.steer" | "talk.session.close" | "talk.voice.complete" | "talk.client.say" | "talk.dictation.recovery" => "operator.talk",
        "tools.invoke" | "worktrees.list" | "worktrees.branches" | "worktrees.create" | "skills.library.save" | "skills.library.mutate" | "skills.library.activate" | "skills.library.import" | "skills.library.upload" | "sessions.fork" | "sessions.goal.update" | "sessions.goal.clear" | "sessions.groups.defaults" | "message.action" | "send" | "agent" | "agent.wait" | "poll" | "sessions.steer" | "push.test" | "push.web.vapidPublicKey" | "push.web.subscribe" | "push.web.unsubscribe" | "push.web.test" | "push.web.preferences.set" | "chat.toolTitles" | "sessions.catalog.continue" | "sessions.catalog.archive" | "sessions.dispatch" | "sessions.reclaim" | "ui.command" | "session.discussion.open" | "session.visibility.set" | "session.members.add" | "session.members.remove" | "session.suggestions.add" | "session.suggestions.resolve" | "session.reactions.set" | "session.typing" | "sessions.companion.reset" | "sessions.patchMany" | "projects.add" | "projects.searchRemote" | "portal.open" | "portal.close" | "sessions.move" | "sessions.assignOwner" | "sessions.github.confirm" | "sessions.title.prepare" | "session.publicShare.set" | "computer.invoke" | "sessions.activitySummary.ensure" | "transcripts.summarize" | "sessions.providerReview.continue" | "portal.session.list" | "portal.session.open" | "portal.session.close" | "sessions.catalog.import" | "mcp.app.onboard" | "mcp.app.discover" | "mcp.app.launch" | "mcp.app.mention" | "mcp.app.formResource" | "mcp.app.writeResource" | "sessions.processes.stop" | "chat.predict" | "sessions.github.action" | "chat.pendingInputs.dismiss" | "chat.steerNow" | "sessions.steerTarget" | "sessions.steerActive" | "projects.moveSessionOptions" | "projects.moveSession" | "session.members.setAccess" | "worktrees.sessionOwners" | "chat.videoUpload" | "monclaw.setup.welcome.start" | "session.members.revokeToolGrant" => "operator.write",
        "environments.list" | "environments.status" | "sessions.files.download" | "artifacts.list" | "artifacts.get" | "artifacts.download" | "skills.library.list" | "skills.library.read" | "skills.securityVerdicts" | "skills.skillCard" | "skills.curator.status" | "skills.proposals.list" | "skills.proposals.inspect" | "skills.proposals.historyStatus" | "sessions.viewers.set" | "sessions.branches.list" | "assistant.media.get" | "push.web.preferences.get" | "controlUi.githubPreview" | "controlUi.sessionPullRequests.subscribe" | "controlUi.sessionPreview" | "sessions.diff" | "sessions.catalog.list" | "sessions.catalog.read" | "plugin.surface.refresh" | "session.discussion.info" | "sessions.observer.visibility" | "session.members.list" | "session.suggestions.list" | "session.reactions.list" | "sessions.companion.ask" | "sessions.companion.state" | "skills.proposals.events.list" | "projects.list" | "device.scopes.requestUpgrade" | "device.scopes.waitUpgrade" | "portal.list" | "tools.github.status" | "session.members.listEvidence" | "sessions.github.options" | "sessions.github.status" | "canvas.document.view" | "canvas.document.preview" | "computer.status" | "controlUi.sessionPullRequests.checks" | "environments.session.status" | "sessions.setInvolvement" | "controlUi.linkPreview" | "controlUi.githubDetail" | "webSearch.status" | "mcp.app.subscribeResource" | "mcp.app.unsubscribeResource" | "mcp.app.openFile" | "sessions.files.assets" | "templates.catalog.search" | "templates.catalog.detail" | "templates.catalog.preview" | "templates.add.plan" | "sessions.processes.list" | "ui.command.result" | "projects.checkoutOptions" | "sessions.github.readiness" | "sessions.files.preview" | "sessions.files.preview.release" | "sessions.catalog.resolve" | "monclawId.status" | "monclawId.account" => "operator.read",
        "sessions.github.publish" => "operator.sessions.write",
        "tools.github.read" | "tools.github.search" | "monclawId.membership" | "monclawId.enrollment.pending" | "monclawId.enrollment.approve" | "sessions.catalog.route" | "chat.pendingInputs.own" => "operator.sessions.read",
        "cron.reauthorize" => "operator.cron",
        _ => return None,
    })
}

/// Metode yang boleh dipanggil koneksi peran node.
const METODE_NODE: &[&str] = &[
    "health", "status", "system-presence", "presence.activity",
    "node.pending.pull", "node.pending.drain", "node.pending.ack",
    "node.invoke.result", "node.invoke.progress", "node.event",
    "node.pluginTools.update", "node.skills.update",
    "exec.approval.request", "exec.approval.waitDecision",
    "exec.approval.get",
    "skills.bins", "node.pluginSurface.refresh",
    "node.runnerInventory.update",
];

#[derive(Clone)]
pub struct KonteksProtokol {
    pub config: Config,
    pub state_dir: PathBuf,
    /// Token gateway wajib (dari config gateway.token_env), bila ada.
    pub token: Option<String>,
    /// Token dari header Authorization / query saat upgrade (cadangan;
    /// jalur utama Control UI adalah params.auth.token).
    pub token_header: Option<String>,
    pub mulai: Instant,
    /// Serialisasi putaran agen, dibagi dengan endpoint HTTP.
    pub kunci_agen: Arc<Mutex<()>>,
    /// Di-set false saat koneksi WS ditutup; thread chat berhenti
    /// mengirim event ke koneksi mati.
    pub hidup: Arc<AtomicBool>,
    /// Registry bersama antar-koneksi (pairing/node/presence/...).
    pub registry: Arc<Registry>,
    /// Berkas config yang ditulis config.set/patch/apply.
    pub config_path: PathBuf,
}

impl KonteksProtokol {
    pub fn baru(config: Config, state_dir: PathBuf, token: Option<String>,
                kunci_agen: Arc<Mutex<()>>) -> Self {
        let registry = Registry::baru(&state_dir, config.clone());
        let config_path = std::env::var("MONCLAW_CONFIG_PATH").ok()
            .filter(|v| !v.trim().is_empty()).map(PathBuf::from)
            .unwrap_or_else(|| state_dir.join("monclaw.json"));
        Self {
            config, state_dir, token, token_header: None,
            mulai: Instant::now(), kunci_agen,
            hidup: Arc::new(AtomicBool::new(true)),
            registry, config_path,
        }
    }

    /// Pakai registry bersama milik Gateway (antar-koneksi).
    pub fn dengan_registry(mut self, registry: Arc<Registry>) -> Self {
        self.registry = registry;
        self
    }
    fn uptime_ms(&self) -> u64 { self.mulai.elapsed().as_millis() as u64 }
}

#[derive(Debug, PartialEq)]
pub enum Aksi {
    Lanjut,
    /// Tutup koneksi dengan kode + alasan (mis. 1008 pelanggaran kebijakan).
    Tutup(u16, String),
}

/// Pengirim frame milik koneksi, aman dipakai thread chat streaming.
pub type PengirimFrame = Arc<dyn Fn(Value) + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
pub struct FrameReq {
    pub id: String,
    pub method: String,
    pub params: Value,
}

/// Parse frame permintaan klien {type:"req", id, method, params?}.
pub fn parse_frame(teks: &str) -> Result<FrameReq, String> {
    let v: Value = serde_json::from_str(teks)
        .map_err(|e| format!("invalid request frame: {e}"))?;
    let obj = v.as_object().ok_or("invalid request frame")?;
    if obj.get("type").and_then(|t| t.as_str()) != Some("req") {
        return Err("invalid request frame".into());
    }
    let id = obj.get("id").and_then(|i| i.as_str()).filter(|s| !s.is_empty())
        .ok_or("invalid request frame: id wajib ada")?.to_string();
    let method = obj.get("method").and_then(|m| m.as_str()).filter(|s| !s.is_empty())
        .ok_or("invalid request frame: method wajib ada")?.to_string();
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));
    Ok(FrameReq { id, method, params })
}

pub fn frame_res_ok(id: &str, payload: Value) -> Value {
    json!({"type": "res", "id": id, "ok": true, "payload": payload})
}

pub fn frame_res_error(id: &str, kode: &str, pesan: &str, details: Option<Value>) -> Value {
    let mut error = Map::new();
    error.insert("code".into(), json!(kode));
    error.insert("message".into(), json!(pesan));
    if let Some(d) = details { error.insert("details".into(), d); }
    json!({"type": "res", "id": id, "ok": false, "error": Value::Object(error)})
}

pub fn frame_event(event: &str, payload: Value, seq: Option<u64>) -> Value {
    let mut f = json!({"type": "event", "event": event, "payload": payload});
    if let Some(s) = seq { f["seq"] = json!(s); }
    f
}

pub fn sekarang_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64).unwrap_or(0)
}

static PENGHITUNG_ID: AtomicU64 = AtomicU64::new(0);

pub fn id_unik(awalan: &str) -> String {
    let n = PENGHITUNG_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos()).unwrap_or(0);
    format!("{awalan}-{nanos:x}-{n:x}")
}

pub(crate) fn hash_fnv(teks: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in teks.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Kunci sesi protokol ("agent:main:main", "agent:main:<nama>", atau kunci
/// polos) -> id berkas sesi Rust. Sesi utama berbagi berkas "utama" dengan
/// endpoint /chat lama.
pub fn kunci_ke_id_sesi(kunci: &str) -> String {
    let sisa = kunci.strip_prefix("agent:")
        .and_then(|s| s.split_once(':').map(|(_, r)| r))
        .unwrap_or(kunci);
    if sisa == "main" || sisa.is_empty() { return "utama".into(); }
    sisa.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

pub fn id_sesi_ke_kunci(id: &str) -> String {
    if id == "utama" { KUNCI_SESI_UTAMA.into() }
    else { format!("agent:{AGEN_BAWAAN}:{id}") }
}

// ---------- Payload bersama ----------

pub(crate) fn pisah_model(model: &str) -> (String, String) {
    match model.split_once('/') {
        Some((p, m)) => (p.to_string(), m.to_string()),
        None => ("monclaw".into(), model.to_string()),
    }
}

pub(crate) struct InfoSesi {
    pub(crate) id: String,
    pub(crate) sesi: Sesi,
    pub(crate) diubah_ms: u64,
}

pub(crate) fn daftar_sesi(state_dir: &PathBuf) -> Vec<InfoSesi> {
    let dir = state_dir.join("sessions");
    let mut hasil = Vec::new();
    if let Ok(entri) = std::fs::read_dir(&dir) {
        for e in entri.flatten() {
            let jalur = e.path();
            if jalur.extension().and_then(|x| x.to_str()) != Some("json") { continue; }
            let Some(id) = jalur.file_stem().and_then(|s| s.to_str()).map(String::from)
                else { continue };
            let sesi = Sesi::muat(state_dir, &id);
            let diubah_ms = e.metadata().and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(sesi.created_at.saturating_mul(1000));
            hasil.push(InfoSesi { id, sesi, diubah_ms });
        }
    }
    if !hasil.iter().any(|s| s.id == "utama") {
        let sesi = Sesi::muat(state_dir, "utama");
        hasil.push(InfoSesi {
            diubah_ms: sesi.created_at.saturating_mul(1000),
            id: "utama".into(), sesi,
        });
    }
    hasil.sort_by(|a, b| b.diubah_ms.cmp(&a.diubah_ms));
    hasil
}

fn potong(teks: &str, maks: usize) -> String {
    let bersih: String = teks.split_whitespace().collect::<Vec<_>>().join(" ");
    if bersih.chars().count() <= maks { bersih }
    else { bersih.chars().take(maks).collect::<String>() + "…" }
}

pub(crate) fn baris_sesi(info: &InfoSesi, config: &Config) -> Value {
    let kunci = id_sesi_ke_kunci(&info.id);
    let pesan_nyata: Vec<_> = info.sesi.messages.iter()
        .filter(|m| m.role != Peran::System).collect();
    let judul = pesan_nyata.iter().find(|m| m.role == Peran::User)
        .map(|m| potong(&m.content, 80));
    let terakhir = pesan_nyata.last().map(|m| potong(&m.content, 160));
    let (provider, model) = pisah_model(&config.agents.model);
    let mut baris = json!({
        "key": kunci,
        "sessionId": info.id,
        "kind": "direct",
        "chatType": "direct",
        "agentId": AGEN_BAWAAN,
        "isMain": info.id == "utama",
        "hasMessages": !pesan_nyata.is_empty(),
        "updatedAt": info.diubah_ms,
        "lastActivityAt": info.diubah_ms,
        "model": model,
        "modelProvider": provider,
        "status": "done",
    });
    if let Some(j) = judul { baris["derivedTitle"] = json!(j); }
    if let Some(t) = terakhir { baris["lastMessagePreview"] = json!(t); }
    baris
}

fn ringkasan_sesi_health(ctx: &KonteksProtokol) -> Value {
    let sesi = daftar_sesi(&ctx.state_dir);
    let recent: Vec<Value> = sesi.iter().take(10).map(|s| json!({
        "key": id_sesi_ke_kunci(&s.id),
        "updatedAt": s.diubah_ms,
        "age": sekarang_ms().saturating_sub(s.diubah_ms),
    })).collect();
    json!({
        "path": ctx.state_dir.join("sessions").display().to_string(),
        "count": sesi.len(),
        "recent": recent,
    })
}

/// Bentuk HealthSummary TS (server-methods/health.ts unpublishedHealth +
/// snapshot): ok, ts, durationMs, channels, channelOrder, channelLabels,
/// heartbeatSeconds, defaultAgentId, agents, sessions.
fn payload_health(ctx: &KonteksProtokol) -> Value {
    let ringkasan = ringkasan_sesi_health(ctx);
    let kanal = methods::tangani("channels.status", &json!({}), ctx,
        &mut SesiProtokol::baru(Arc::new(|_| {})))
        .and_then(|r| r.ok()).unwrap_or_else(|| json!({}));
    json!({
        "ok": true,
        "coreReady": true,
        "ts": sekarang_ms(),
        "durationMs": 0,
        "channels": kanal.get("channels").cloned().unwrap_or_else(|| json!({})),
        "channelOrder": kanal.get("channelOrder").cloned().unwrap_or_else(|| json!([])),
        "channelLabels": kanal.get("channelLabels").cloned().unwrap_or_else(|| json!({})),
        "heartbeatSeconds": 0,
        "defaultAgentId": AGEN_BAWAAN,
        "agents": [{
            "agentId": AGEN_BAWAAN,
            "name": "MonClaw",
            "isDefault": true,
            "heartbeat": {
                "enabled": false, "every": "0m", "everyMs": null,
                "prompt": "", "target": "none", "ackMaxChars": 0,
            },
            "sessions": ringkasan.clone(),
        }],
        "sessions": ringkasan,
    })
}

/// StatusSummary TS adalah Record bebas; isi fakta gateway Rust yang nyata.
fn payload_status(ctx: &KonteksProtokol) -> Value {
    let sesi = daftar_sesi(&ctx.state_dir);
    json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "protocol": VERSI_PROTOKOL,
        "model": methods::config_bersama(ctx).agents.model,
        "defaultAgentId": AGEN_BAWAAN,
        "mainSessionKey": KUNCI_SESI_UTAMA,
        "stateDir": ctx.state_dir.display().to_string(),
        "uptimeMs": ctx.uptime_ms(),
        "authMode": if ctx.token.is_some() { "token" } else { "none" },
        "sessions": {"count": sesi.len()},
        "channels": {},
        "heartbeat": {"enabled": false},
    })
}

pub(crate) fn payload_config_get(ctx: &KonteksProtokol) -> Value {
    // Config bersama registry (config.set/patch terlihat koneksi lain),
    // nilai sensitif dibuang rekursif (padanan redactConfigSnapshot TS).
    let config = methods::config_bersama(ctx);
    let bersih = methods::redaksi_config(&config);
    let hash = hash_fnv(&bersih.to_string());
    let jalur = ctx.config_path.display().to_string();
    json!({
        "path": jalur,
        "exists": ctx.config_path.is_file(),
        "raw": null,
        "parsed": bersih.clone(),
        "sourceConfig": bersih.clone(),
        "resolved": bersih.clone(),
        "valid": true,
        "runtimeConfig": bersih.clone(),
        "config": bersih,
        "hash": hash,
        "configRevisionHash": hash,
        "appliedConfigHash": hash,
        "issues": [],
        "warnings": [],
        "legacyIssues": [],
    })
}

pub(crate) fn pesan_ke_json(sesi: &Sesi) -> Vec<Value> {
    let mut hasil = Vec::new();
    for (i, m) in sesi.messages.iter().enumerate() {
        let peran = match m.role {
            Peran::System => continue,
            Peran::User => "user",
            Peran::Assistant => "assistant",
            Peran::Tool => "toolResult",
        };
        let mut isi = Vec::new();
        if !m.content.is_empty() {
            isi.push(json!({"type": "text", "text": m.content}));
        }
        for tc in &m.tool_calls {
            isi.push(json!({
                "type": "toolCall", "id": tc.id, "name": tc.name,
                "arguments": tc.arguments,
            }));
        }
        let mut pesan = json!({
            "role": peran,
            "content": isi,
            "timestamp": sesi.created_at.saturating_mul(1000) + i as u64,
        });
        if m.role == Peran::Tool {
            if let Some(id) = &m.tool_call_id { pesan["toolCallId"] = json!(id); }
            if let Some(nama) = &m.name { pesan["toolName"] = json!(nama); }
        }
        hasil.push(pesan);
    }
    hasil
}

fn payload_chat_history(ctx: &KonteksProtokol, params: &Value) -> Result<Value, String> {
    let kunci = params.get("sessionKey").and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("chat.history: sessionKey wajib ada")?;
    let id = kunci_ke_id_sesi(kunci);
    let sesi = Sesi::muat(&ctx.state_dir, &id);
    let mut pesan = pesan_ke_json(&sesi);
    if let Some(batas) = params.get("limit").and_then(|v| v.as_u64()) {
        let batas = batas as usize;
        if pesan.len() > batas { pesan.drain(..pesan.len() - batas); }
    }
    let (provider, model) = pisah_model(&ctx.config.agents.model);
    Ok(json!({
        "sessionKey": kunci,
        "sessionId": id,
        "messages": pesan,
        "pendingInputs": {"items": [], "total": 0, "hasQueuedInput": false, "queuedCount": 0},
        "defaults": {"model": model, "modelProvider": provider},
        "sessionInfo": {
            "key": kunci, "sessionId": id, "agentId": AGEN_BAWAAN,
            "model": model, "modelProvider": provider, "hasActiveRun": false,
        },
    }))
}

// ---------- Sesi protokol per koneksi ----------

pub struct SesiProtokol {
    pub conn_id: String,
    nonce: String,
    terhubung: bool,
    pub(crate) scopes: Vec<String>,
    pub(crate) client_id: String,
    pub(crate) client_mode: String,
    pub(crate) role: String,
    pub(crate) device_id: Option<String>,
    seq_event: Arc<AtomicU64>,
    pengirim: PengirimFrame,
}

impl SesiProtokol {
    pub fn baru(pengirim: PengirimFrame) -> Self {
        Self {
            pengirim,
            conn_id: id_unik("conn"),
            nonce: id_unik("nonce"),
            terhubung: false,
            scopes: Vec::new(),
            client_id: String::new(),
            client_mode: String::new(),
            role: "operator".into(),
            device_id: None,
            seq_event: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn sudah_terhubung(&self) -> bool { self.terhubung }

    /// Event pertama dari server setelah upgrade WS (connection.ts TS).
    pub fn frame_challenge(&self) -> Value {
        frame_event("connect.challenge", json!({
            "nonce": self.nonce,
            "ts": sekarang_ms(),
            "capabilities": [],
        }), None)
    }

    fn event(&self, nama: &str, payload: Value) -> Value {
        let seq = self.seq_event.fetch_add(1, Ordering::Relaxed) + 1;
        frame_event(nama, payload, Some(seq))
    }

    /// Tangani satu frame teks klien. `kirim` mengirim satu frame JSON ke
    /// klien; chat.send memakai thread terpisah untuk event streaming
    /// supaya loop baca tetap bisa menerima frame lain (mis. chat.abort).
    pub fn tangani_teks(&mut self, teks: &str, ctx: &KonteksProtokol) -> Aksi {
        let kirim = Arc::clone(&self.pengirim);
        let kirim = &*kirim;
        let frame = match parse_frame(teks) {
            Ok(f) => f,
            Err(e) => {
                if !self.terhubung {
                    return Aksi::Tutup(1008, e);
                }
                // Frame rusak setelah connect: TS menutup koneksi; kita
                // balas error tanpa id yang bisa dikorelasikan tidak
                // mungkin, jadi tutup juga agar perilaku jelas.
                return Aksi::Tutup(1008, e);
            }
        };
        if !self.terhubung {
            if frame.method != "connect" {
                kirim(frame_res_error(&frame.id, "INVALID_REQUEST",
                    "invalid handshake: first request must be connect", None));
                return Aksi::Tutup(1008,
                    "invalid handshake: first request must be connect".into());
            }
            return self.tangani_connect(&frame, ctx);
        }
        if frame.method == "connect" {
            kirim(frame_res_error(&frame.id, "INVALID_REQUEST",
                "already connected", None));
            return Aksi::Lanjut;
        }
        self.dispatch(&frame, ctx)
    }

    fn tangani_connect(&mut self, frame: &FrameReq, ctx: &KonteksProtokol) -> Aksi {
        let pengirim = Arc::clone(&self.pengirim);
        let kirim = &*pengirim;
        let p = &frame.params;
        let tolak = |pesan: &str, details: Option<Value>| -> Aksi {
            kirim(frame_res_error(&frame.id, "INVALID_REQUEST", pesan, details));
            Aksi::Tutup(1008, pesan.to_string())
        };
        let min = p.get("minProtocol").and_then(|v| v.as_u64());
        let max = p.get("maxProtocol").and_then(|v| v.as_u64());
        let (Some(min), Some(max)) = (min, max) else {
            return tolak("invalid connect params: minProtocol/maxProtocol wajib ada", None);
        };
        if max < VERSI_PROTOKOL || min > VERSI_PROTOKOL {
            return tolak("protocol mismatch", Some(json!({
                "clientMinProtocol": min,
                "clientMaxProtocol": max,
                "expectedProtocol": VERSI_PROTOKOL,
                "minProtocol": VERSI_PROTOKOL,
                "maxProtocol": VERSI_PROTOKOL,
            })));
        }
        let client = p.get("client");
        let ambil = |k: &str| client.and_then(|c| c.get(k))
            .and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
        let (Some(client_id), Some(_versi), Some(platform), Some(client_mode)) =
            (ambil("id"), ambil("version"), ambil("platform"), ambil("mode"))
        else {
            return tolak(
                "invalid connect params: client.id/version/platform/mode wajib ada", None);
        };
        let peran = p.get("role").and_then(|v| v.as_str()).unwrap_or("operator");
        if peran != "operator" && peran != "node" {
            return tolak(&format!(
                "role \"{peran}\" tidak didukung gateway MonClaw Rust (operator/node)"),
                None);
        }
        let peran = peran.to_string();
        // Identitas perangkat + permukaan node dari params connect.
        let device = p.get("device");
        let device_id = device.and_then(|d| d.get("id"))
            .and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
        let public_key = device.and_then(|d| d.get("publicKey"))
            .and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
        let mut info_perangkat = json!({
            "deviceId": device_id, "publicKey": public_key,
            "displayName": ambil("displayName"), "platform": platform,
            "deviceFamily": ambil("deviceFamily"),
            "clientId": client_id, "clientMode": client_mode,
            "modelIdentifier": ambil("modelIdentifier"),
            "version": ambil("version"),
            "caps": p.get("caps").cloned().unwrap_or_else(|| json!([])),
            "commands": p.get("commands").cloned().unwrap_or_else(|| json!([])),
            "permissions": p.get("permissions").cloned().unwrap_or_else(|| json!({})),
        });
        if let Some(obj) = info_perangkat.as_object_mut() {
            obj.retain(|_, v| !v.is_null());
        }
        let auth = p.get("auth");
        let ambil_auth = |k: &str| auth.and_then(|a| a.get(k))
            .and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
        let token_diberi = ambil_auth("token");
        let password_diberi = ambil_auth("password");
        let device_token = ambil_auth("deviceToken");
        let bootstrap_token = ambil_auth("bootstrapToken");

        let diminta: Vec<String> = p.get("scopes").and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|s| s.as_str())
                .filter(|s| SCOPE_OPERATOR.contains(s))
                .map(String::from).collect())
            .unwrap_or_default();
        let scopes_diminta = if peran == "node" {
            Vec::new()
        } else if diminta.is_empty() {
            SCOPE_OPERATOR.iter().map(|s| s.to_string()).collect()
        } else { diminta.clone() };

        // 0) Tanda tangan perangkat: bila params.device ada, wajib sah
        //    kriptografis (persis connect-auth.ts TS) sebelum auth lain.
        let mut scopes_terverifikasi: Option<Vec<String>> = None;
        if let Some(device_obj) = device.filter(|d| d.is_object()) {
            let tolak_perangkat = |reason: &str, pesan: &str| -> Aksi {
                tolak(pesan, Some(json!({
                    "code": "DEVICE_AUTH_INVALID", "reason": reason,
                })))
            };
            let (Some(dev_id), Some(pk), Some(signature)) = (
                device_id.clone(), public_key.clone(),
                device_obj.get("signature").and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty()).map(String::from),
            ) else {
                return tolak_perangkat("device-identity-incomplete",
                    "device identity incomplete");
            };
            match crate::ed25519::device_id_dari_kunci(&pk) {
                Some(derived) if derived == dev_id => {}
                _ => return tolak_perangkat("device-id-mismatch",
                    "device identity mismatch"),
            }
            let signed_at = device_obj.get("signedAt")
                .and_then(|v| v.as_u64());
            let sekarang = sekarang_ms();
            match signed_at {
                Some(sa) if sa.abs_diff(sekarang) <= 2 * 60 * 1000 => {}
                _ => return tolak_perangkat("device-signature-stale",
                    "device signature expired"),
            }
            let signed_at = signed_at.expect("tervalidasi");
            let nonce_diberi = device_obj.get("nonce")
                .and_then(|v| v.as_str()).map(|s| s.trim().to_string())
                .unwrap_or_default();
            if nonce_diberi.is_empty() {
                return tolak_perangkat("device-nonce-missing",
                    "device nonce required");
            }
            if nonce_diberi != self.nonce {
                return tolak_perangkat("device-nonce-mismatch",
                    "device nonce mismatch");
            }
            // Kandidat scopes yang mungkin ditandatangani klien:
            // scopes mentah params, hasil filter operator, bawaan
            // gateway, dan kosong (node). Yang cocok dicatat dan
            // membatasi jalur reconnect terpairing di bawah.
            let scopes_mentah: Vec<String> = p.get("scopes")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|s| s.as_str())
                    .map(String::from).collect())
                .unwrap_or_default();
            let mut kandidat: Vec<Vec<String>> = Vec::new();
            for calon in [scopes_mentah, diminta.clone(),
                          scopes_diminta.clone(), Vec::new()] {
                if !kandidat.contains(&calon) { kandidat.push(calon); }
            }
            let token_payload = token_diberi.as_deref()
                .or(device_token.as_deref())
                .or(bootstrap_token.as_deref());
            let platform_c = ambil("platform");
            let family_c = ambil("deviceFamily");
            for calon in kandidat {
                let bahan = crate::ed25519::BahanTandaTangan {
                    device_id: &dev_id,
                    client_id: &client_id,
                    client_mode: &client_mode,
                    role: &peran,
                    scopes: &calon,
                    signed_at_ms: signed_at,
                    token: token_payload,
                    nonce: &nonce_diberi,
                    platform: platform_c.as_deref(),
                    device_family: family_c.as_deref(),
                };
                if crate::ed25519::verifikasi_tanda_tangan_perangkat(
                    &pk, &signature, &bahan).is_some() {
                    scopes_terverifikasi = Some(calon);
                    break;
                }
            }
            if scopes_terverifikasi.is_none() {
                return tolak_perangkat("device-signature",
                    "device signature invalid");
            }
            // Normalisasi publicKey tersimpan ke base64url raw supaya
            // perbandingan pairing tidak tergantung encoding (PEM/raw).
            if let Some(raw) = crate::ed25519::kunci_publik_raw(&pk) {
                info_perangkat["publicKey"] = json!(base64url(&raw));
            }
        }

        // 1) Token perangkat sah.
        let scopes_token = match (&device_id, &device_token) {
            (Some(id), Some(token)) => ctx.registry.baca(|dok|
                methods::verifikasi_token_perangkat(dok, id, &peran, token)),
            _ => None,
        };
        // 2) Bootstrap token dari device.pair.setupCode.
        let bootstrap = bootstrap_token.as_ref().and_then(|token| {
            let hash = sha256_hex(token.as_bytes());
            ctx.registry.baca(|dok| crate::registry::larik(dok, "setupCodes")
                .iter().find(|s| s.get("bootstrapTokenHash")
                    .and_then(|v| v.as_str()) == Some(&hash)
                    && s.get("expiresAtMs").and_then(|v| v.as_u64())
                        .map(|exp| exp > sekarang_ms()).unwrap_or(false))
                .cloned())
        });
        // 3) Token gateway / tanpa auth.
        let gateway_ok = match &ctx.token {
            None => Some("none"),
            Some(wajib) => {
                if token_diberi.as_deref() == Some(wajib.as_str())
                    || ctx.token_header.as_deref() == Some(wajib.as_str()) {
                    Some("token")
                } else if password_diberi.as_deref() == Some(wajib.as_str()) {
                    Some("password")
                } else { None }
            }
        };
        // 4) Perangkat terpairing reconnect: tanda tangan sudah
        //    terverifikasi di gerbang 0 dan publicKey cocok dengan
        //    yang terpairing (dibandingkan ternormalisasi raw).
        let pk_normal = public_key.as_deref()
            .and_then(crate::ed25519::kunci_publik_raw)
            .map(|raw| base64url(&raw));
        let terpairing_cocok = match (&device_id, &pk_normal) {
            (Some(id), Some(pk)) if scopes_terverifikasi.is_some() =>
                ctx.registry.baca(|dok|
                    methods::cari_perangkat(dok, id)
                        .map(|d| d.get("publicKey")
                            .and_then(|v| v.as_str())
                            .and_then(crate::ed25519::kunci_publik_raw)
                            .map(|raw| base64url(&raw))
                            .as_deref() == Some(pk.as_str()))
                        .unwrap_or(false)),
            _ => false,
        };

        let mut token_baru: Option<String> = None;
        let (metode_auth, scopes) = if let Some(scopes) = scopes_token {
            ("deviceToken", if peran == "node" { Vec::new() } else { scopes })
        } else if let (Some(setup), Some(_id)) = (&bootstrap, &device_id) {
            let access = setup.get("access").and_then(|v| v.as_str())
                .unwrap_or("limited").to_string();
            let scopes = if peran == "node" || access == "node" {
                Vec::new()
            } else if access == "full" {
                SCOPE_OPERATOR.iter().map(|s| s.to_string()).collect()
            } else {
                vec!["operator.read".into(), "operator.write".into(),
                     "operator.sessions.read".into(),
                     "operator.sessions.write".into()]
            };
            let setup_id = setup.get("setupId").cloned().unwrap_or(Value::Null);
            let info = info_perangkat.clone();
            let peran2 = peran.clone();
            let scopes2 = scopes.clone();
            token_baru = Some(ctx.registry.ubah(|dok| {
                let (_perangkat, token) = methods::pasangkan_perangkat(
                    dok, &info, &peran2, &scopes2, "bootstrap");
                if let Some(entri) = seksi_larik(dok, "setupCodes").iter_mut()
                    .find(|s| s.get("setupId") == Some(&setup_id)) {
                    entri["completion"] = json!({
                        "setupId": setup_id,
                        "deviceId": info.get("deviceId").cloned().unwrap_or(Value::Null),
                        "deviceName": info.get("displayName").cloned().unwrap_or(Value::Null),
                        "access": access,
                        "ts": sekarang_ms(),
                    });
                }
                token
            }));
            ("bootstrap", scopes)
        } else if let Some(metode) = gateway_ok {
            // Perangkat yang ikut connect dengan auth gateway sah
            // dipasangkan sekalian (alur Control UI); token hanya
            // diterbitkan bila belum ada token aktif untuk peran ini.
            if let Some(id) = &device_id {
                let info = info_perangkat.clone();
                let peran2 = peran.clone();
                let scopes2 = scopes_diminta.clone();
                let id2 = id.clone();
                token_baru = ctx.registry.ubah(|dok| {
                    let ada_token_aktif = methods::cari_perangkat(dok, &id2)
                        .and_then(|d| d.pointer(&format!("/tokens/{peran2}")))
                        .map(|t| t.get("tokenHash").is_some()
                            && t.get("revokedAtMs").is_none())
                        .unwrap_or(false);
                    let (_p, token) = methods::pasangkan_perangkat(
                        dok, &info, &peran2, &scopes2,
                        if metode == "none" { "silent" } else { "owner" });
                    if ada_token_aktif { None } else { Some(token) }
                });
            }
            (metode, scopes_diminta.clone())
        } else if terpairing_cocok {
            let info = info_perangkat.clone();
            let peran2 = peran.clone();
            // Hanya scopes yang benar-benar ditandatangani perangkat.
            let scopes2 = if peran == "node" {
                Vec::new()
            } else {
                scopes_terverifikasi.clone()
                    .unwrap_or_else(|| scopes_diminta.clone())
                    .into_iter()
                    .filter(|s| SCOPE_OPERATOR.contains(&s.as_str()))
                    .collect()
            };
            token_baru = Some(ctx.registry.ubah(|dok| {
                let (_p, token) = methods::pasangkan_perangkat(
                    dok, &info, &peran2, &scopes2, "owner");
                token
            }));
            ("deviceToken", scopes2)
        } else if let Some(id) = &device_id {
            // Perangkat tak dikenal + auth gateway gagal: buat
            // permintaan pairing, operator menyetujui dari UI.
            let info = info_perangkat.clone();
            let peran2 = peran.clone();
            let scopes2 = scopes_diminta.clone();
            let request_id = ctx.registry.ubah(|dok|
                methods::minta_pairing(dok, &info, &peran2, &scopes2));
            let permintaan = ctx.registry.baca(|dok|
                crate::registry::larik(dok, "pendingDevices").iter()
                    .find(|x| x.get("requestId").and_then(|v| v.as_str())
                        == Some(&request_id)).cloned());
            if let Some(permintaan) = permintaan {
                ctx.registry.siarkan_operator(frame_event(
                    "device.pair.requested", permintaan, None));
            }
            let _ = id;
            return tolak("pairing required: device is not paired",
                Some(json!({
                    "code": "PAIRING_REQUIRED",
                    "reason": "not-paired",
                    "requestId": request_id,
                })));
        } else if token_diberi.is_none() && password_diberi.is_none()
            && ctx.token_header.is_none() {
            return tolak("unauthorized: gateway token missing", Some(json!({
                "code": "AUTH_TOKEN_MISSING",
                "authReason": "token_missing",
                "canRetryWithDeviceToken": false,
            })));
        } else {
            return tolak("unauthorized: gateway token mismatch", Some(json!({
                "code": "AUTH_TOKEN_MISMATCH",
                "authReason": "token_mismatch",
                "canRetryWithDeviceToken": false,
            })));
        };

        self.scopes = scopes;
        self.client_id = client_id;
        self.client_mode = client_mode;
        self.role = peran.clone();
        self.device_id = if peran == "node" {
            Some(device_id.clone().unwrap_or_else(|| self.client_id.clone()))
        } else {
            device_id.clone()
        };
        self.terhubung = true;
        if peran == "node" {
            let node_id = self.device_id.clone().unwrap_or_default();
            let info = info_perangkat.clone();
            ctx.registry.ubah(|dok| methods::catat_node(dok, &node_id, &info, true));
        }
        ctx.registry.daftar_koneksi(Koneksi {
            conn_id: self.conn_id.clone(),
            role: peran.clone(),
            device_id: self.device_id.clone(),
            client_id: self.client_id.clone(),
            mode: self.client_mode.clone(),
            scopes: self.scopes.clone(),
            terhubung_ms: sekarang_ms(),
            aktivitas: None,
            pengirim: Arc::clone(&self.pengirim),
        });
        let hello = self.payload_hello(ctx, metode_auth, token_baru.as_deref());
        kirim(frame_res_ok(&frame.id, hello));
        kirim(self.event("health", payload_health(ctx)));
        ctx.registry.siarkan_operator_kecuali(frame_event("presence", json!({
            "entries": ctx.registry.presence(), "ts": sekarang_ms(),
        }), None), Some(&self.conn_id));
        if peran == "node" {
            if let Some(node_id) = self.device_id.clone() {
                methods::flush_invoke_node(ctx, &node_id);
            }
        }
        Aksi::Lanjut
    }

    fn payload_hello(&self, ctx: &KonteksProtokol, metode_auth: &str,
                     device_token: Option<&str>) -> Value {
        let mut hello = json!({
            "type": "hello-ok",
            "protocol": VERSI_PROTOKOL,
            "server": {
                "version": env!("CARGO_PKG_VERSION"),
                "connId": self.conn_id,
                "controlUiBuildSource": "bundled",
            },
            "features": {
                "methods": METODE_DIDUKUNG,
                "events": EVENT_DIDUKUNG,
                "capabilities": [],
            },
            "snapshot": {
                "presence": ctx.registry.presence(),
                "health": payload_health(ctx),
                "stateVersion": {"presence": 1, "health": 1},
                "uptimeMs": ctx.uptime_ms(),
                "stateDir": ctx.state_dir.display().to_string(),
                "sessionDefaults": {
                    "defaultAgentId": AGEN_BAWAAN,
                    "modelConfigured": true,
                    "mainKey": "main",
                    "mainSessionKey": KUNCI_SESI_UTAMA,
                    "scope": "per-sender",
                },
                "authMode": if ctx.token.is_some() { "token" } else { "none" },
            },
            "auth": {
                "method": metode_auth,
                "role": self.role,
                "scopes": self.scopes,
                "deviceToken": device_token,
                "roleAllowsAdmin": self.scopes.iter().any(|s| s == "operator.admin"),
            },
            "policy": {
                "maxPayload": MAKS_PAYLOAD,
                "maxBufferedBytes": MAKS_BUFFERED,
                "tickIntervalMs": TICK_INTERVAL_MS,
            },
        });
        if device_token.is_none() {
            if let Some(auth) = hello.get_mut("auth")
                .and_then(|a| a.as_object_mut()) {
                auth.remove("deviceToken");
            }
        }
        hello
    }

    /// Koneksi WS ditutup: lepas presence, catat node putus, siarkan.
    pub fn putus(&self, ctx: &KonteksProtokol) {
        if !self.terhubung { return; }
        ctx.registry.lepas_koneksi(&self.conn_id);
        if self.role == "node" {
            if let Some(node_id) = &self.device_id {
                let node_id = node_id.clone();
                ctx.registry.ubah(|dok| {
                    let nodes = crate::registry::seksi_objek(dok, "nodes");
                    if let Some(node) = nodes.get_mut(&node_id) {
                        node["lastDisconnectedAtMs"] = json!(sekarang_ms());
                    }
                });
            }
        }
        ctx.registry.siarkan_operator_kecuali(frame_event("presence", json!({
            "entries": ctx.registry.presence(), "ts": sekarang_ms(),
        }), None), Some(&self.conn_id));
    }

    fn punya_scope(&self, wajib: &str) -> bool {
        self.scopes.iter().any(|s| s == "operator.admin" || s == wajib)
            // Scope sesi adalah turunan read/write operator di TS.
            || (wajib == "operator.sessions.read"
                && self.scopes.iter().any(|s| s == "operator.read"))
            || (wajib == "operator.write"
                && self.scopes.iter().any(|s| s == "operator.sessions.write"))
            || (wajib == "operator.sessions.write"
                && self.scopes.iter().any(|s| s == "operator.write"))
    }

    fn dispatch(&mut self, frame: &FrameReq, ctx: &KonteksProtokol) -> Aksi {
        let pengirim = Arc::clone(&self.pengirim);
        let kirim = &*pengirim;
        let metode = frame.method.as_str();
        if !METODE_DIDUKUNG.contains(&metode) {
            kirim(frame_res_error(&frame.id, "INVALID_REQUEST",
                &format!("unknown method: {metode}"), None));
            return Aksi::Lanjut;
        }
        if self.role == "node" {
            if !METODE_NODE.contains(&metode) {
                kirim(frame_res_error(&frame.id, "FORBIDDEN",
                    &format!("method {metode} tidak untuk peran node"),
                    Some(json!({"code": "MISSING_SCOPE",
                                "missingScope": "node"}))));
                return Aksi::Lanjut;
            }
        } else if METODE_NODE.contains(&metode)
            && !matches!(metode, "health" | "status" | "system-presence"
                | "presence.activity" | "exec.approval.request"
                | "exec.approval.waitDecision" | "exec.approval.get")
            && !self.scopes.iter().any(|s| s == "operator.admin") {
            kirim(frame_res_error(&frame.id, "FORBIDDEN",
                &format!("missing scope: node"),
                Some(json!({"code": "MISSING_SCOPE",
                            "missingScope": "node",
                            "requiredScopes": ["node"]}))));
            return Aksi::Lanjut;
        } else if let Some(wajib) = scope_wajib(metode) {
            if !self.punya_scope(wajib) {
                kirim(frame_res_error(&frame.id, "FORBIDDEN",
                    &format!("missing scope: {wajib}"), Some(json!({
                        "code": "MISSING_SCOPE",
                        "missingScope": wajib,
                        "requiredScopes": [wajib],
                    }))));
                return Aksi::Lanjut;
            }
        }
        if metode == "chat.send" {
            return self.tangani_chat_send(frame, ctx);
        }
        // Metode di methods.rs didahulukan (implementasi nyata);
        // sisanya handler inti di bawah.
        if let Some(hasil) = methods::tangani(metode, &frame.params, ctx, self) {
            match hasil {
                Ok(payload) => kirim(frame_res_ok(&frame.id, payload)),
                Err(e) => kirim(frame_res_error(&frame.id, e.kode, &e.pesan, None)),
            }
            return Aksi::Lanjut;
        }
        if let Some(hasil) = crate::lanjut::tangani(metode, &frame.params, ctx, self) {
            match hasil {
                Ok(payload) => kirim(frame_res_ok(&frame.id, payload)),
                Err(e) => kirim(frame_res_error(&frame.id, e.kode, &e.pesan, None)),
            }
            return Aksi::Lanjut;
        }
        if let Some(hasil) = crate::sisa::tangani(metode, &frame.params, ctx, self) {
            match hasil {
                Ok(payload) => kirim(frame_res_ok(&frame.id, payload)),
                Err(e) => kirim(frame_res_error(&frame.id, e.kode, &e.pesan, None)),
            }
            return Aksi::Lanjut;
        }
        match self.hasil_metode(metode, &frame.params, ctx) {
            Ok(payload) => kirim(frame_res_ok(&frame.id, payload)),
            Err(e) => kirim(frame_res_error(&frame.id, "INVALID_REQUEST", &e, None)),
        }
        Aksi::Lanjut
    }
}

impl SesiProtokol {
    fn hasil_metode(&mut self, metode: &str, params: &Value,
                    ctx: &KonteksProtokol) -> Result<Value, String> {
        let (provider, model) = pisah_model(&ctx.config.agents.model);
        Ok(match metode {
            "health" => payload_health(ctx),
            "status" => payload_status(ctx),
            "config.get" => payload_config_get(ctx),
            "config.schema" => json!({
                "schema": methods::skema_config(),
                "uiHints": {},
                "version": env!("CARGO_PKG_VERSION"),
            }),
            "agents.list" => json!({
                "defaultId": AGEN_BAWAAN,
                "mainKey": "main",
                "scope": "per-sender",
                "agents": [{
                    "id": AGEN_BAWAAN,
                    "name": "MonClaw",
                    "identity": {"name": "MonClaw"},
                    "workspace": ctx.config.agents.workspace.clone()
                        .unwrap_or_else(|| ctx.state_dir.join("workspace")
                            .display().to_string()),
                    "model": {"primary": ctx.config.agents.model,
                              "fallbacks": ctx.config.agents.fallback_models},
                }],
            }),
            "agent.identity.get" => json!({
                "agentId": AGEN_BAWAAN,
                "name": "MonClaw",
                "identity": {"name": "MonClaw"},
            }),
            "gateway.identity.get" => json!({
                "version": env!("CARGO_PKG_VERSION"),
                "protocol": VERSI_PROTOKOL,
                "connId": self.conn_id,
            }),
            "models.list" => {
                let mut models = vec![json!({
                    "id": model, "name": model, "provider": provider,
                    "recommended": true,
                })];
                for cadangan in &ctx.config.agents.fallback_models {
                    let (p, m) = pisah_model(cadangan);
                    models.push(json!({"id": m, "name": m, "provider": p}));
                }
                for (nama_provider, pcfg) in &ctx.config.models.providers {
                    for m in &pcfg.models {
                        if !models.iter().any(|x| x["id"] == json!(m)
                            && x["provider"] == json!(nama_provider)) {
                            models.push(json!({
                                "id": m, "name": m, "provider": nama_provider,
                            }));
                        }
                    }
                }
                json!({"models": models})
            }
            // Bentuk kosong yang sah secara skema TS: gateway Rust belum
            // punya subsistem ini, UI menampilkan keadaan kosong, bukan error.
            "commands.list" => json!({"commands": []}),
            "channels.status" => json!({
                "ts": sekarang_ms(),
                "channelOrder": [],
                "channelLabels": {},
                "channels": {},
                "channelAccounts": {},
                "channelDefaultAccountId": {},
            }),
            "cron.list" => json!({"jobs": [], "total": 0, "hasMore": false}),
            "cron.status" => json!({
                "enabled": false, "triggersEnabled": false, "jobs": 0,
                "nextWakeAtMs": null,
            }),
            "node.list" => json!({"nodes": []}),
            "device.pair.list" => json!({"pending": [], "paired": []}),
            "exec.approvals.get" => json!({
                "path": ctx.state_dir.join("exec-approvals.json").display().to_string(),
                "exists": false,
                "hash": hash_fnv(""),
                "file": {"version": 1, "defaults": {}, "agents": {}},
            }),
            "exec.approval.list" => json!({"approvals": []}),
            "skills.status" => json!({
                "workspaceDir": ctx.state_dir.join("workspace").display().to_string(),
                "managedSkillsDir": ctx.state_dir.join("skills").display().to_string(),
                "skills": [],
            }),
            "logs.tail" => json!({
                "file": ctx.state_dir.join("logs/gateway.log").display().to_string(),
                "cursor": 0,
                "size": 0,
                "lines": [],
            }),
            "usage.status" => json!({
                "updatedAt": sekarang_ms(),
                "providers": [],
            }),
            "sessions.usage" => json!({
                "updatedAt": sekarang_ms(),
                "startDate": null,
                "endDate": null,
                "sessions": [],
                "totals": {
                    "input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0,
                    "totalTokens": 0, "totalCost": 0,
                    "inputCost": 0, "outputCost": 0,
                    "cacheReadCost": 0, "cacheWriteCost": 0,
                    "missingCostEntries": 0,
                },
                "aggregates": {"messages": {"total": 0}, "tools": {"totalCalls": 0}},
            }),
            "system-presence" => json!([{
                "connectionId": self.conn_id,
                "clientId": self.client_id,
                "mode": self.client_mode,
                "ts": sekarang_ms(),
                "roles": ["operator"],
                "scopes": self.scopes,
            }]),
            "last-heartbeat" => json!({"ts": null, "status": null}),
            "wake" => json!({"ok": true}),
            "talk.config" => json!({"config": {"session": {"mainKey": "main"}}}),
            "sessions.list" => {
                let semua = daftar_sesi(&ctx.state_dir);
                let batas = params.get("limit").and_then(|v| v.as_u64())
                    .map(|n| n as usize).unwrap_or(semua.len());
                let offset = params.get("offset").and_then(|v| v.as_u64())
                    .unwrap_or(0) as usize;
                let halaman: Vec<Value> = semua.iter().skip(offset).take(batas)
                    .map(|s| baris_sesi(s, &ctx.config)).collect();
                let total = semua.len();
                json!({
                    "ts": sekarang_ms(),
                    "path": ctx.state_dir.join("sessions").display().to_string(),
                    "count": halaman.len(),
                    "totalCount": total,
                    "offset": offset,
                    "hasMore": offset + halaman.len() < total,
                    "defaults": {"model": model, "modelProvider": provider,
                                 "contextTokens": null},
                    "sessions": halaman,
                })
            }
            "sessions.create" => {
                let kunci_diminta = params.get("key").and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty()).map(String::from);
                let id = match &kunci_diminta {
                    Some(k) => kunci_ke_id_sesi(k),
                    None => id_unik("sesi"),
                };
                let sesi = Sesi::muat(&ctx.state_dir, &id);
                sesi.simpan(&ctx.state_dir)?;
                json!({
                    "ok": true,
                    "key": id_sesi_ke_kunci(&id),
                    "sessionId": id,
                    "agentId": AGEN_BAWAAN,
                })
            }
            "sessions.delete" => {
                let kunci = params.get("key").and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .ok_or("sessions.delete: key wajib ada")?;
                let id = kunci_ke_id_sesi(kunci);
                let jalur = Sesi::jalur(&ctx.state_dir, &id);
                let terhapus = std::fs::remove_file(&jalur).is_ok();
                json!({
                    "ok": true,
                    "key": kunci,
                    "deleted": terhapus,
                    "archived": [],
                    "purgeStatus": if terhapus { "purged" } else { "already-absent" },
                })
            }
            "sessions.reset" => {
                let kunci = params.get("key").and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .ok_or("sessions.reset: key wajib ada")?;
                let id = kunci_ke_id_sesi(kunci);
                Sesi::baru(&id).simpan(&ctx.state_dir)?;
                json!({"ok": true, "key": kunci, "sessionId": id})
            }
            "sessions.subscribe" | "sessions.unsubscribe"
            | "sessions.messages.subscribe" | "sessions.messages.unsubscribe" => {
                json!({"ok": true, "subscribed": metode.ends_with("subscribe")
                    && !metode.contains("unsubscribe")})
            }
            // Putaran agen belum bisa dibatalkan dari luar; jawab jujur.
            "chat.abort" | "sessions.abort" => {
                json!({"ok": true, "aborted": false, "runIds": []})
            }
            "chat.history" | "chat.startup" => {
                let mut payload = payload_chat_history(ctx, params)?;
                if metode == "chat.startup" {
                    payload["resolution"] = json!({
                        "ok": true,
                        "key": params.get("sessionKey").cloned()
                            .unwrap_or_else(|| json!(KUNCI_SESI_UTAMA)),
                        "agentId": AGEN_BAWAAN,
                    });
                }
                payload
            }
            lain => return Err(format!("unknown method: {lain}")),
        })
    }

    fn tangani_chat_send(&mut self, frame: &FrameReq, ctx: &KonteksProtokol) -> Aksi {
        let pengirim = Arc::clone(&self.pengirim);
        let kirim = &*pengirim;
        let p = &frame.params;
        let kunci = p.get("sessionKey").and_then(|v| v.as_str())
            .filter(|s| !s.is_empty()).map(String::from);
        let pesan = p.get("message").and_then(|v| v.as_str()).map(String::from);
        let (Some(kunci), Some(pesan)) = (kunci, pesan) else {
            kirim(frame_res_error(&frame.id, "INVALID_REQUEST",
                "chat.send: sessionKey dan message wajib ada", None));
            return Aksi::Lanjut;
        };
        let run_id = p.get("idempotencyKey").and_then(|v| v.as_str())
            .filter(|s| !s.is_empty()).map(String::from)
            .unwrap_or_else(|| id_unik("run"));
        // Ack dulu seperti TS, lalu event chat delta/final dari thread.
        kirim(frame_res_ok(&frame.id, json!({
            "runId": run_id, "status": "started",
        })));
        self.mulai_chat(ctx, &kunci, &pesan, &run_id);
        Aksi::Lanjut
    }

    /// Mulai putaran chat streaming di thread latar (chat.send /
    /// sessions.send berbagi jalur ini).
    pub(crate) fn mulai_chat(&self, ctx: &KonteksProtokol, kunci: &str,
                             pesan: &str, run_id: &str) {
        let ctx2 = ctx.clone();
        let seq_event = Arc::clone(&self.seq_event);
        let pengirim = Arc::clone(&self.pengirim);
        let (kunci, pesan, run_id) =
            (kunci.to_string(), pesan.to_string(), run_id.to_string());
        std::thread::spawn(move || {
            jalankan_chat(&ctx2, &kunci, &pesan, &run_id, &seq_event,
                          &move |f| pengirim(f));
        });
    }
}

fn event_chat(seq_event: &Arc<AtomicU64>, run_id: &str, kunci: &str,
              seq_run: u64, isi: Value) -> Value {
    let mut payload = json!({
        "runId": run_id,
        "sessionKey": kunci,
        "agentId": AGEN_BAWAAN,
        "seq": seq_run,
    });
    if let (Some(dst), Some(src)) = (payload.as_object_mut(), isi.as_object()) {
        for (k, v) in src { dst.insert(k.clone(), v.clone()); }
    }
    let seq = seq_event.fetch_add(1, Ordering::Relaxed) + 1;
    frame_event("chat", payload, Some(seq))
}

/// Jalankan satu putaran agen dan alirkan event chat delta/final/error,
/// lalu sessions.changed. Dipakai thread chat (atau sinkron di tes).
fn jalankan_chat(ctx: &KonteksProtokol, kunci: &str, pesan: &str, run_id: &str,
                 seq_event: &Arc<AtomicU64>, kirim: &(dyn Fn(Value) + Sync)) {
    let id_sesi = kunci_ke_id_sesi(kunci);
    let seq_run = AtomicU64::new(0);
    let hasil = (|| -> Result<String, String> {
        let _penjaga = ctx.kunci_agen.lock().unwrap_or_else(|e| e.into_inner());
        let agen = Agen::dari_config(&methods::config_bersama(ctx),
                                     &ctx.state_dir)?;
        let mut sesi = Sesi::muat(&ctx.state_dir, &id_sesi);
        let h = agen.putaran_stream(&mut sesi, pesan, &mut |delta| {
            if !ctx.hidup.load(Ordering::Relaxed) || delta.is_empty() { return; }
            let n = seq_run.fetch_add(1, Ordering::Relaxed) + 1;
            kirim(event_chat(seq_event, run_id, kunci, n, json!({
                "state": "delta",
                "deltaText": delta,
            })));
        })?;
        sesi.simpan(&ctx.state_dir)?;
        Ok(h.jawaban)
    })();
    if !ctx.hidup.load(Ordering::Relaxed) { return; }
    let n = seq_run.fetch_add(1, Ordering::Relaxed) + 1;
    match hasil {
        Ok(jawaban) => kirim(event_chat(seq_event, run_id, kunci, n, json!({
            "state": "final",
            "message": {
                "role": "assistant",
                "content": [{"type": "text", "text": jawaban}],
                "timestamp": sekarang_ms(),
            },
            "stopReason": "stop",
        }))),
        Err(e) => kirim(event_chat(seq_event, run_id, kunci, n, json!({
            "state": "error",
            "errorMessage": e,
            "errorKind": "unknown",
        }))),
    }
    let seq = seq_event.fetch_add(1, Ordering::Relaxed) + 1;
    kirim(frame_event("sessions.changed", json!({
        "sessionKey": kunci,
        "reason": "chat",
        "ts": sekarang_ms(),
    }), Some(seq)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn konteks(token: Option<&str>) -> (KonteksProtokol, PathBuf) {
        let state = std::env::temp_dir()
            .join(format!("monclaw-proto-test-{}-{}", std::process::id(), id_unik("t")));
        std::fs::create_dir_all(&state).unwrap();
        let mut config = Config::default();
        config.agents.model = "mock/mock".into();
        (KonteksProtokol::baru(config, state.clone(),
            token.map(String::from), Arc::new(Mutex::new(()))), state)
    }

    fn penampung() -> (PengirimFrame, Arc<Mutex<Vec<Value>>>) {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let salin = Arc::clone(&frames);
        (Arc::new(move |f| salin.lock().unwrap().push(f)), frames)
    }

    fn frame_connect(id: &str, auth: Value) -> String {
        json!({
            "type": "req", "id": id, "method": "connect",
            "params": {
                "minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "monclaw-control-ui", "version": "2026.12.17",
                           "platform": "web", "mode": "ui"},
                "role": "operator",
                "scopes": ["operator.admin", "operator.read", "operator.write"],
                "auth": auth,
            },
        }).to_string()
    }

    fn req(id: &str, metode: &str, params: Value) -> String {
        json!({"type": "req", "id": id, "method": metode, "params": params}).to_string()
    }

    #[test]
    fn parse_frame_req_dan_tolak_rusak() {
        let f = parse_frame(r#"{"type":"req","id":"1","method":"health"}"#).unwrap();
        assert_eq!(f.method, "health");
        assert_eq!(f.params, json!({}));
        assert!(parse_frame("bukan json").is_err());
        assert!(parse_frame(r#"{"type":"event","event":"tick"}"#).is_err());
        assert!(parse_frame(r#"{"type":"req","method":"health"}"#).is_err());
        assert!(parse_frame(r#"{"type":"req","id":"","method":"health"}"#).is_err());
    }

    #[test]
    fn kunci_sesi_bolak_balik() {
        assert_eq!(kunci_ke_id_sesi("agent:main:main"), "utama");
        assert_eq!(kunci_ke_id_sesi("agent:main:kerja"), "kerja");
        assert_eq!(kunci_ke_id_sesi("utama"), "utama");
        assert_eq!(id_sesi_ke_kunci("utama"), "agent:main:main");
        assert_eq!(id_sesi_ke_kunci("kerja"), "agent:main:kerja");
    }

    #[test]
    fn handshake_connect_hello_ok() {
        let (ctx, state) = konteks(None);
        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        let challenge = sesi.frame_challenge();
        assert_eq!(challenge["type"], "event");
        assert_eq!(challenge["event"], "connect.challenge");
        assert!(challenge["payload"]["nonce"].as_str().is_some());
        // Frame pertama bukan connect -> ditolak + tutup 1008.
        let aksi = sesi.tangani_teks(&req("0", "health", json!({})), &ctx);
        assert!(matches!(aksi, Aksi::Tutup(1008, _)));
        assert_eq!(frames.lock().unwrap()[0]["error"]["code"], "INVALID_REQUEST");

        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        let aksi = sesi.tangani_teks(&frame_connect("c1", json!({})), &ctx);
        assert_eq!(aksi, Aksi::Lanjut);
        assert!(sesi.sudah_terhubung());
        let frames = frames.lock().unwrap();
        let res = &frames[0];
        assert_eq!(res["type"], "res");
        assert_eq!(res["id"], "c1");
        assert_eq!(res["ok"], true);
        let hello = &res["payload"];
        assert_eq!(hello["type"], "hello-ok");
        assert_eq!(hello["protocol"], 4);
        assert!(hello["server"]["connId"].as_str().is_some());
        assert!(hello["features"]["methods"].as_array().unwrap()
            .iter().any(|m| m == "chat.send"));
        assert_eq!(hello["snapshot"]["sessionDefaults"]["mainSessionKey"],
                   "agent:main:main");
        assert_eq!(hello["auth"]["role"], "operator");
        assert_eq!(hello["auth"]["method"], "none");
        assert_eq!(hello["policy"]["tickIntervalMs"], 30_000);
        assert_eq!(frames[1]["event"], "health");
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn handshake_token_salah_dan_hilang_ditolak() {
        let (ctx, state) = konteks(Some("rahasia-uji"));
        for (auth, kode) in [
            (json!({}), "AUTH_TOKEN_MISSING"),
            (json!({"token": "salah"}), "AUTH_TOKEN_MISMATCH"),
        ] {
            let (pengirim, frames) = penampung();
            let mut sesi = SesiProtokol::baru(pengirim);
            let aksi = sesi.tangani_teks(&frame_connect("c1", auth), &ctx);
            assert!(matches!(aksi, Aksi::Tutup(1008, _)), "{aksi:?}");
            assert!(!sesi.sudah_terhubung());
            let frames = frames.lock().unwrap();
            assert_eq!(frames[0]["ok"], false);
            assert_eq!(frames[0]["error"]["code"], "INVALID_REQUEST");
            assert_eq!(frames[0]["error"]["details"]["code"], kode);
        }
        // Token benar lewat auth.token dan lewat auth.password.
        for auth in [json!({"token": "rahasia-uji"}),
                     json!({"password": "rahasia-uji"})] {
            let (pengirim, frames) = penampung();
            let mut sesi = SesiProtokol::baru(pengirim);
            assert_eq!(sesi.tangani_teks(&frame_connect("c1", auth), &ctx),
                       Aksi::Lanjut);
            assert_eq!(frames.lock().unwrap()[0]["payload"]["auth"]["method"]
                .as_str().unwrap().len() > 0, true);
        }
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn handshake_protokol_tidak_cocok_ditolak() {
        let (ctx, state) = konteks(None);
        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        let frame = json!({
            "type": "req", "id": "c1", "method": "connect",
            "params": {"minProtocol": 1, "maxProtocol": 3,
                "client": {"id": "x", "version": "1", "platform": "web",
                           "mode": "ui"}},
        }).to_string();
        assert!(matches!(sesi.tangani_teks(&frame, &ctx), Aksi::Tutup(1008, _)));
        let frames = frames.lock().unwrap();
        assert_eq!(frames[0]["error"]["details"]["expectedProtocol"], 4);
        let _ = std::fs::remove_dir_all(&state);
    }


    #[test]
    fn handshake_tanda_tangan_perangkat_diverifikasi() {
        let (ctx, state) = konteks(None);
        let scopes: Vec<String> = ["operator.admin", "operator.read",
            "operator.write"].iter().map(|s| s.to_string()).collect();
        let buat_frame = |device: Value| json!({
            "type": "req", "id": "c1", "method": "connect",
            "params": {
                "minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "monclaw-control-ui", "version": "1",
                           "platform": "web", "mode": "ui"},
                "role": "operator",
                "scopes": scopes,
                "device": device,
                "auth": {},
            },
        }).to_string();
        // Tanda tangan sah atas nonce challenge -> terhubung.
        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        let nonce = sesi.frame_challenge()["payload"]["nonce"]
            .as_str().unwrap().to_string();
        let (_id, device) = crate::ed25519::uji::perangkat(
            &[11u8; 32], "monclaw-control-ui", "ui", "operator",
            &scopes, None, &nonce, Some("web"), None);
        let aksi = sesi.tangani_teks(&buat_frame(device.clone()), &ctx);
        assert_eq!(aksi, Aksi::Lanjut, "{:?}", frames.lock().unwrap());
        assert!(sesi.sudah_terhubung());

        // Kasus tolak: buat device per sesi (nonce challenge cocok)
        // lalu mutasi satu hal; reason harus persis pola TS.
        for reason in ["device-signature", "device-signature-stale",
                       "device-id-mismatch", "device-nonce-mismatch"] {
            let (pengirim, frames) = penampung();
            let mut sesi = SesiProtokol::baru(pengirim);
            let nonce = sesi.frame_challenge()["payload"]["nonce"]
                .as_str().unwrap().to_string();
            let nonce_tanda = if reason == "device-nonce-mismatch" {
                "nonce-lain".to_string()
            } else { nonce.clone() };
            let (_id, mut device) = crate::ed25519::uji::perangkat(
                &[11u8; 32], "monclaw-control-ui", "ui", "operator",
                &scopes, None, &nonce_tanda, Some("web"), None);
            match reason {
                "device-signature" => {
                    let sig = device["signature"].as_str().unwrap()
                        .to_string();
                    let mut chars: Vec<char> = sig.chars().collect();
                    chars[5] = if chars[5] == 'A' { 'B' } else { 'A' };
                    device["signature"] =
                        json!(chars.into_iter().collect::<String>());
                }
                "device-signature-stale" => {
                    device["signedAt"] = json!(
                        device["signedAt"].as_u64().unwrap()
                            - 10 * 60 * 1000);
                }
                "device-id-mismatch" => {
                    device["id"] = json!("0".repeat(64));
                }
                _ => {}
            }
            let aksi = sesi.tangani_teks(&buat_frame(device), &ctx);
            assert!(matches!(aksi, Aksi::Tutup(1008, _)),
                    "{reason}: {aksi:?}");
            assert!(!sesi.sudah_terhubung());
            let frames = frames.lock().unwrap();
            assert_eq!(frames[0]["error"]["code"], "INVALID_REQUEST",
                       "{reason}");
            assert_eq!(frames[0]["error"]["details"]["code"],
                       "DEVICE_AUTH_INVALID", "{reason}");
            assert_eq!(frames[0]["error"]["details"]["reason"], reason);
        }
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn dispatch_metode_inti_dan_tidak_dikenal() {
        let (ctx, state) = konteks(None);
        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        sesi.tangani_teks(&frame_connect("c1", json!({})), &ctx);
        for (id, metode, params) in [
            ("1", "health", json!({})),
            ("2", "status", json!({})),
            ("3", "config.get", json!({})),
            ("4", "sessions.list", json!({"limit": 10})),
            ("5", "agents.list", json!({})),
            ("6", "models.list", json!({})),
            ("7", "chat.history", json!({"sessionKey": "agent:main:main"})),
            ("8", "channels.status", json!({})),
            ("9", "cron.list", json!({})),
        ] {
            assert_eq!(sesi.tangani_teks(&req(id, metode, params), &ctx),
                       Aksi::Lanjut, "{metode}");
        }
        sesi.tangani_teks(&req("x", "metode.ngawur", json!({})), &ctx);
        let frames = frames.lock().unwrap();
        let cari = |id: &str| frames.iter()
            .find(|f| f["type"] == "res" && f["id"] == id).unwrap().clone();
        assert_eq!(cari("1")["payload"]["ok"], true);
        assert_eq!(cari("2")["payload"]["model"], "mock/mock");
        assert_eq!(cari("3")["payload"]["valid"], true);
        assert!(cari("3")["payload"]["hash"].as_str().is_some());
        let daftar = cari("4");
        assert_eq!(daftar["payload"]["sessions"][0]["key"], "agent:main:main");
        assert_eq!(cari("5")["payload"]["defaultId"], "main");
        assert_eq!(cari("6")["payload"]["models"][0]["provider"], "mock");
        assert_eq!(cari("7")["payload"]["messages"], json!([]));
        assert_eq!(cari("8")["payload"]["channelOrder"].as_array().unwrap().len(), 8);
        assert_eq!(cari("9")["payload"]["jobs"], json!([]));
        let ngawur = cari("x");
        assert_eq!(ngawur["ok"], false);
        assert_eq!(ngawur["error"]["message"], "unknown method: metode.ngawur");
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn dispatch_scope_kurang_ditolak() {
        let (ctx, state) = konteks(None);
        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        let frame = json!({
            "type": "req", "id": "c1", "method": "connect",
            "params": {"minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "x", "version": "1", "platform": "web",
                           "mode": "ui"},
                "scopes": ["operator.read"]},
        }).to_string();
        sesi.tangani_teks(&frame, &ctx);
        sesi.tangani_teks(&req("1", "chat.send", json!({
            "sessionKey": "agent:main:main", "message": "halo",
            "idempotencyKey": "r1"})), &ctx);
        let frames = frames.lock().unwrap();
        let res = frames.iter().find(|f| f["id"] == "1").unwrap();
        assert_eq!(res["ok"], false);
        assert_eq!(res["error"]["code"], "FORBIDDEN");
        assert_eq!(res["error"]["details"]["missingScope"], "operator.write");
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn chat_send_mock_stream_delta_final() {
        let (ctx, state) = konteks(None);
        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        sesi.tangani_teks(&frame_connect("c1", json!({})), &ctx);
        sesi.tangani_teks(&req("s1", "chat.send", json!({
            "sessionKey": "agent:main:main",
            "message": "halo protokol",
            "idempotencyKey": "run-uji-1",
        })), &ctx);
        // Ack started datang sinkron sebelum event streaming thread.
        {
            let frames = frames.lock().unwrap();
            let ack = frames.iter().find(|f| f["id"] == "s1").unwrap();
            assert_eq!(ack["payload"]["status"], "started");
            assert_eq!(ack["payload"]["runId"], "run-uji-1");
        }
        let batas = Instant::now() + std::time::Duration::from_secs(10);
        loop {
            {
                let frames = frames.lock().unwrap();
                let final_ada = frames.iter().any(|f|
                    f["event"] == "chat" && f["payload"]["state"] == "final");
                if final_ada { break; }
            }
            assert!(Instant::now() < batas, "event final tidak datang");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let frames = frames.lock().unwrap();
        let delta: Vec<_> = frames.iter().filter(|f|
            f["event"] == "chat" && f["payload"]["state"] == "delta").collect();
        assert!(!delta.is_empty(), "delta streaming wajib ada: {frames:?}");
        assert_eq!(delta[0]["payload"]["runId"], "run-uji-1");
        assert_eq!(delta[0]["payload"]["sessionKey"], "agent:main:main");
        let final_frame = frames.iter().find(|f|
            f["event"] == "chat" && f["payload"]["state"] == "final").unwrap();
        let teks = final_frame["payload"]["message"]["content"][0]["text"]
            .as_str().unwrap();
        assert!(teks.contains("halo protokol"), "{teks}");
        // Riwayat tersimpan di sesi utama yang sama dengan /chat.
        let tersimpan = Sesi::muat(&state, "utama");
        assert!(tersimpan.messages.iter()
            .any(|m| m.role == Peran::User && m.content == "halo protokol"));
        let _ = std::fs::remove_dir_all(&state);
    }
}
