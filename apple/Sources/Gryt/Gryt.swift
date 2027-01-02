import Foundation
import GrytFFI

public enum Command: Encodable, Sendable {
    case ping(id: Int)
    case connect(host: String, secure: Bool? = nil, nickname: String? = nil, secret: String? = nil, invite: String? = nil)
    case join(conversationId: String)
    case channelClose(conversationId: String)
    case markRead(conversationId: String?)
    case notifyMenu(conversationId: String)
    case scopeOpen(channelId: String)
    case channelPoster(channelId: String, server: String, width: Double, height: Double, scale: Double, light: Bool)
    case channelSave(channelId: String?, name: String, kind: String, description: String, folder: String? = nil)
    case channelDelete(channelId: String)
    case sidebarMove(id: String, up: Bool)
    case hideMuted(Bool)
    case scopeChoose(value: String)
    case scopeRole(roleId: String)
    case scopeCell(roleId: String, permission: String)
    case scopeSave
    case scopeFollow
    case send(conversationId: String, text: String, files: [OutgoingFile] = [], replyTo: String? = nil, threadId: String? = nil)
    case threadStart(conversationId: String, rootMessageId: String)
    case threadFetch(conversationId: String, threadId: String, before: String? = nil)
    case threadClose
    case threadStatus(conversationId: String, threadId: String, status: String, answerMessageId: String? = nil)
    case threadTags(conversationId: String, threadId: String, tagIds: [String])
    case forumFilter(filter: String? = nil, tags: [String]? = nil)
    case forumCreate(title: String, text: String, tagIds: [String])
    case readmeEdit(pageId: String?)
    case readmeSave(title: String, text: String, rules: Bool)
    case readmeCancel
    case readmeAgree(pageId: String)
    case readmeBanner(pageId: String?, file: OutgoingFile?)
    case readmeSwitch(pageId: String?, key: String, on: Bool)
    case readmeApplyAll(pageId: String)
    case readmeMove(pageId: String, up: Bool)
    case readmeDelete(pageId: String)
    case readmeFile(OutgoingFile)
    case pin(conversationId: String, messageId: String, pinned: Bool)
    case pollVote(conversationId: String, messageId: String, choices: [Int])
    case react(conversationId: String, messageId: String, src: String, record: Bool)
    case quickReactions
    case emojiPicker
    case emojiSearch(query: String)
    case mentionCandidates(requestId: String, conversationId: String, query: String, sigil: String)
    case typing(conversationId: String, threadId: String?, typing: Bool)
    case search(query: String, conversationId: String? = nil)
    case poll(conversationId: String, question: String, options: [String], multi: Bool, anonymous: Bool, endsInSeconds: Int?, allowedRoles: [String]?)
    case pins(conversationId: String)
    case history(_ kind: HistoryPage, conversationId: String, messageId: String? = nil)
    case edit(conversationId: String, messageId: String, text: String, original: String)
    case delete(conversationId: String, messageId: String)
    case reportMessage(conversationId: String, messageId: String)
    case reportMlsMessage(conversationId: String, messageId: String, senderId: String, text: String)
    case lanScan(start: Bool)
    case dmOpen(serverUserId: String)
    // The newest messages, or from the oldest one shown, further back than it, or far enough to hold one.
    case dmHistory(conversationId: String, from: String? = nil, older: Bool = false, through: String? = nil)
    case dmPictures(conversationId: String)
    case dmFind(query: String)
    case notices(utcOffset: Int, servers: [String: String])
    case noticesSeen
    case noticesRead(host: String? = nil, conversationId: String? = nil, kind: String? = nil)
    case noticesClear
    case ownerTourSeen
    case dmMode(conversationId: String, peer: String)
    case dmSend(conversationId: String, id: String, text: String, replyTo: String? = nil, files: [OutgoingFile] = [])
    case dmChange(conversationId: String, kind: String, id: String, text: String? = nil, original: String? = nil)
    case reachable(ids: [String])
    case friends
    case unread
    case friend(action: String, serverUserId: String)
    case friendConfirm(serverUserId: String)
    case messageRequest(conversationId: String, accept: Bool)
    case block(serverUserId: String)
    case unblock(serverUserId: String)
    // How loud somebody is for you, 0 to 200. Nobody given only reads them back, and no percent sets them back to 100.
    case userVolumes(serverUserId: String?, percent: Int?)
    case groupCreate(memberIds: [String])
    case groupRename(conversationId: String, name: String?)
    case groupAdd(conversationId: String, serverUserId: String)
    case groupLeave(conversationId: String)
    case groupSend(conversationId: String, id: String, text: String, plaintextOk: Bool, replyTo: String? = nil, files: [OutgoingFile] = [])
    case voiceJoin(channelId: String, mic: String? = nil, session: String? = nil)
    case voiceLeave
    case voiceMute(muted: Bool, deafened: Bool)
    case videoWatch(user: String, track: Int, on: Bool)
    case camera(on: Bool)
    case screen(on: Bool)
    case callRing(conversationId: String)
    case callDecline(conversationId: String)
    case callCancel(conversationId: String)
    case profile
    case account
    case accountSignIn(device: String, platform: String, register: Bool, issuer: String? = nil, identityService: String? = nil, accounts: String? = nil)
    case accountCallback(url: String)
    case accountSignOut
    case setNickname(String)
    case setPicture(path: String, mime: String)
    case theme(id: String?)
    case themePresets
    case dmThemes
    case dmArt(key: String, width: Int, height: Int, host: String? = nil, saving: Bool = false)
    case themeStore(dir: String, previews: String?)
    case dmThemeSet(conversationId: String, id: String?)
    case themeMake(ThemePair, pick: Int)
    case themeTurn(path: String, dark: Bool)
    case themeWear(conversationId: String, ThemePair, pick: Int)
    case themeRead(input: String)
    case themeSave(input: String, name: String)
    case themeDelete(id: String)
    case themeEditor(id: String?, appearance: String)
    case themeEdit(id: String?, appearance: String, kind: String, key: String, value: String)
    case owl(nickname: String, px: Int)
    case contactPrefs(messages: String, calls: String)
    case qr(text: String, px: Int)
    case seedWords
    case seedRestore(words: String, hosts: [String])
    case seedNew(hosts: [String])
    case dmDevices
    case dmDeviceRemove(deviceId: String)
    case dmAsk(conversationId: String, action: String, peer: String)
    case dmCodes(peer: String, name: String? = nil, match: String? = nil)
    case approveDeny(askId: String)
    case linkStart(relay: String, name: String, app: String, platform: String, hosts: [String] = [], anyway: Bool = false)
    case linkCommitted(ok: Bool)
    case linkReady(devices: [LinkedDevice])
    case linkJoined(count: Int)
    case linkHistoryKept(ok: Bool)
    case linkStop(reason: String)
    case linkMatch
    case approveStart(relay: String, code: String? = nil, qr: String? = nil)
    case scan(text: String, want: String)
    case approve(servers: [ApprovedServer], name: String)
    case approveStop(reason: String)
    case serverSettings
    case serverSetting(key: String, text: String)
    case serverSwitch(key: String, on: Bool)
    case settingsPage(String)
    // A button on a card, which carries its own command.
    case answer([String: String])
    case invites
    case inviteCreate(InviteDraft)
    case inviteRevoke(code: String)
    case bans
    case unban(grytUserId: String)
    case memberActions(serverUserId: String)
    case kick(serverUserId: String, reason: String)
    case ban(serverUserId: String, name: String, phrase: String, duration: String, reason: String, deleteContent: Bool)
    case serverMute(serverUserId: String, muted: Bool)
    case serverDeafen(serverUserId: String, deafened: Bool)
    case voiceDisconnect(serverUserId: String)
    case reportUser(serverUserId: String, reason: String)
    case memberRoles
    case memberRole(serverUserId: String, role: String, add: Bool)
    case pushRegister(token: String, relay: String?, sandbox: Bool)
    case pushPresence(background: Bool)
    case pushOpen(tag: String, blob: String)
    case pushUnregister(relay: String?)
    case pushLeave(relay: String?)
    case notifyPrefs
    case notifySet(host: String?, level: String?)
    case notifyConversation(host: String, id: String, level: String?)
    case notifyDmText(Bool)
    case notifySound(ringtone: Bool, id: String?)
    case micTest(Bool, mic: String? = nil)
    case report(send: Bool, ReportDraft)
    case linkPreview(url: String, conversationId: String, hosts: [String], theme: String?, open: Bool)
    case openFile(id: String, dir: String)
    case fileLink(url: String)
    case discordOpen(path: String)
    case discordPlan(channelId: String)
    case discordStart(conversationId: String, everything: Bool, dir: String)
    case discordStop
    case memberCard(memberId: String, width: Double, cardHeight: Double?, scale: Double, light: Bool, surface: String)

    private enum Key: String, CodingKey {
        case dir, saving, previews, from, older, through, pictures, accept, match, up, rules
        case replyTo = "reply_to"
        case threadId = "thread_id"
        case rootMessageId = "root_message_id"
        case answerMessageId = "answer_message_id"
        case before, status, filter, tags, title, query, typing
        case tagIds = "tag_ids"
        case count, type, id, host, secure, nickname, secret, text, pinned, action, peer, ids, files, content, original
        case conversationId = "conversation_id"
        case utcOffset = "utc_offset"
        case requestId = "request_id"
        case sigil
        case senderId = "sender_id"
        case messageId = "message_id"
        case pageId = "page_id"
        case serverUserId = "server_user_id"
        case percent
        case memberIds = "member_ids"
        case plaintextOk = "plaintext_ok"
        case channelId = "channel_id"
        case name, mic, muted, deafened, session, px, messages, calls
        case words, hosts, theme, open, invite, relay, app, platform, ok, devices, reason, code, servers, qr, want, anyway
        case token, sandbox, background, tag, blob, device, register, url, path, mime, input
        case appearance, kind, key, value, choices, question, options, multi, anonymous
        case endsInSeconds = "ends_in_seconds"
        case src, record
        case allowedRoles = "allowed_roles"
        case deviceId = "device_id"
        case role, add, phrase, duration, on, everything
        case grytUserId = "gryt_user_id"
        case issuer
        case identityService = "identity_service"
        case accounts
        case deleteContent = "delete_content"
        case level
        case user, track
        case dmText = "dm_text"
        case messageSound = "message_sound"
        case ringtone
        case memberId = "member_id"
        case width, height, scale, light, surface
        case cardHeight = "card_height"
        case roleId = "role_id"
        case permission, pick, to
        case askId = "ask_id"
        case server, description, folder
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        switch self {
        case let .ping(id):
            try c.encode("ping", forKey: .type)
            try c.encode(id, forKey: .id)
        case let .connect(host, secure, nickname, secret, invite):
            try c.encode("connect", forKey: .type)
            try c.encodeIfPresent(invite, forKey: .invite)
            try c.encode(host, forKey: .host)
            try c.encodeIfPresent(secure, forKey: .secure)
            try c.encodeIfPresent(nickname, forKey: .nickname)
            try c.encodeIfPresent(secret, forKey: .secret)
        case let .join(conversationId):
            try c.encode("join", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .channelClose(conversationId):
            try c.encode("channel_close", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .markRead(conversationId):
            try c.encode("mark_read", forKey: .type)
            try c.encodeIfPresent(conversationId, forKey: .conversationId)
        case let .notifyMenu(conversationId):
            try c.encode("notify_menu", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .channelPoster(channelId, server, width, height, scale, light):
            try c.encode("channel_poster", forKey: .type)
            try c.encode(channelId, forKey: .channelId)
            try c.encode(server, forKey: .server)
            try c.encode(width, forKey: .width)
            try c.encode(height, forKey: .height)
            try c.encode(scale, forKey: .scale)
            try c.encode(light, forKey: .light)
        case let .channelSave(channelId, name, kind, description, folder):
            try c.encode("channel_save", forKey: .type)
            try c.encodeIfPresent(channelId, forKey: .channelId)
            try c.encode(name, forKey: .name)
            try c.encode(kind, forKey: .kind)
            try c.encode(description, forKey: .description)
            try c.encodeIfPresent(folder, forKey: .folder)
        case let .channelDelete(channelId):
            try c.encode("channel_delete", forKey: .type)
            try c.encode(channelId, forKey: .channelId)
        case let .hideMuted(on):
            try c.encode("hide_muted", forKey: .type)
            try c.encode(on, forKey: .on)
        case let .sidebarMove(id, up):
            try c.encode("sidebar_move", forKey: .type)
            try c.encode(id, forKey: .id)
            try c.encode(up, forKey: .up)
        case let .scopeOpen(channelId):
            try c.encode("scope_open", forKey: .type)
            try c.encode(channelId, forKey: .channelId)
        case let .scopeChoose(value):
            try c.encode("scope_choose", forKey: .type)
            try c.encode(value, forKey: .value)
        case let .scopeRole(roleId):
            try c.encode("scope_role", forKey: .type)
            try c.encode(roleId, forKey: .roleId)
        case let .scopeCell(roleId, permission):
            try c.encode("scope_cell", forKey: .type)
            try c.encode(roleId, forKey: .roleId)
            try c.encode(permission, forKey: .permission)
        case .scopeSave:
            try c.encode("scope_save", forKey: .type)
        case .scopeFollow:
            try c.encode("scope_follow", forKey: .type)
        case let .send(conversationId, text, files, replyTo, threadId):
            try c.encode("send", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(text, forKey: .text)
            if !files.isEmpty { try c.encode(files, forKey: .files) }
            try c.encodeIfPresent(replyTo, forKey: .replyTo)
            try c.encodeIfPresent(threadId, forKey: .threadId)
        case let .threadStart(conversationId, rootMessageId):
            try c.encode("thread_start", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(rootMessageId, forKey: .rootMessageId)
        case let .threadFetch(conversationId, threadId, before):
            try c.encode("thread_fetch", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(threadId, forKey: .threadId)
            try c.encodeIfPresent(before, forKey: .before)
        case .threadClose:
            try c.encode("thread_close", forKey: .type)
        case let .threadStatus(conversationId, threadId, status, answerMessageId):
            try c.encode("thread_status", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(threadId, forKey: .threadId)
            try c.encode(status, forKey: .status)
            try c.encodeIfPresent(answerMessageId, forKey: .answerMessageId)
        case let .threadTags(conversationId, threadId, tagIds):
            try c.encode("thread_tags", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(threadId, forKey: .threadId)
            try c.encode(tagIds, forKey: .tagIds)
        case let .forumFilter(filter, tags):
            try c.encode("forum_filter", forKey: .type)
            try c.encodeIfPresent(filter, forKey: .filter)
            try c.encodeIfPresent(tags, forKey: .tags)
        case let .forumCreate(title, text, tagIds):
            try c.encode("forum_create", forKey: .type)
            try c.encode(title, forKey: .title)
            try c.encode(text, forKey: .text)
            try c.encode(tagIds, forKey: .tagIds)
        case let .readmeEdit(pageId):
            try c.encode("readme_edit", forKey: .type)
            try c.encodeIfPresent(pageId, forKey: .pageId)
        case let .readmeSave(title, text, rules):
            try c.encode("readme_save", forKey: .type)
            try c.encode(title, forKey: .title)
            try c.encode(text, forKey: .text)
            try c.encode(rules, forKey: .rules)
        case .readmeCancel:
            try c.encode("readme_cancel", forKey: .type)
        case let .readmeAgree(pageId):
            try c.encode("readme_agree", forKey: .type)
            try c.encode(pageId, forKey: .pageId)
        case let .readmeSwitch(pageId, key, on):
            try c.encode("readme_switch", forKey: .type)
            try c.encodeIfPresent(pageId, forKey: .pageId)
            try c.encode(key, forKey: .key)
            try c.encode(on, forKey: .on)
        case let .readmeApplyAll(pageId):
            try c.encode("readme_apply_all", forKey: .type)
            try c.encode(pageId, forKey: .pageId)
        case let .readmeMove(pageId, up):
            try c.encode("readme_move", forKey: .type)
            try c.encode(pageId, forKey: .pageId)
            try c.encode(up, forKey: .up)
        case let .readmeFile(file):
            try file.encode(to: encoder)
            try c.encode("readme_file", forKey: .type)
        case let .readmeDelete(pageId):
            try c.encode("readme_delete", forKey: .type)
            try c.encode(pageId, forKey: .pageId)
        case let .readmeBanner(pageId, file):
            try file?.encode(to: encoder)
            try c.encode("readme_banner", forKey: .type)
            try c.encodeIfPresent(pageId, forKey: .pageId)
        case let .pollVote(conversationId, messageId, choices):
            try c.encode("poll_vote", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(messageId, forKey: .messageId)
            try c.encode(choices, forKey: .choices)
        case let .react(conversationId, messageId, src, record):
            try c.encode("react", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(messageId, forKey: .messageId)
            try c.encode(src, forKey: .src)
            try c.encode(record, forKey: .record)
        case .quickReactions:
            try c.encode("quick_reactions", forKey: .type)
        case .emojiPicker:
            try c.encode("emoji_picker", forKey: .type)
        case let .emojiSearch(query):
            try c.encode("emoji_search", forKey: .type)
            try c.encode(query, forKey: .query)
        case let .mentionCandidates(requestId, conversationId, query, sigil):
            try c.encode("mention_candidates", forKey: .type)
            try c.encode(requestId, forKey: .requestId)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(query, forKey: .query)
            try c.encode(sigil, forKey: .sigil)
        case let .search(query, conversationId):
            try c.encode("search", forKey: .type)
            try c.encode(query, forKey: .query)
            try c.encodeIfPresent(conversationId, forKey: .conversationId)
        case let .typing(conversationId, threadId, typing):
            try c.encode("typing", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encodeIfPresent(threadId, forKey: .threadId)
            try c.encode(typing, forKey: .typing)
        case let .poll(conversationId, question, options, multi, anonymous, endsInSeconds, allowedRoles):
            try c.encode("poll", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(question, forKey: .question)
            try c.encode(options, forKey: .options)
            try c.encode(multi, forKey: .multi)
            try c.encode(anonymous, forKey: .anonymous)
            try c.encode(endsInSeconds, forKey: .endsInSeconds)
            try c.encode(allowedRoles, forKey: .allowedRoles)
        case let .pin(conversationId, messageId, pinned):
            try c.encode("pin", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(messageId, forKey: .messageId)
            try c.encode(pinned, forKey: .pinned)
        case let .pins(conversationId):
            try c.encode("pins", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .history(kind, conversationId, messageId):
            try c.encode("history_\(kind.rawValue)", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encodeIfPresent(messageId, forKey: .messageId)
        case let .edit(conversationId, messageId, text, original):
            try c.encode("edit", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(messageId, forKey: .messageId)
            try c.encode(text, forKey: .text)
            try c.encode(original, forKey: .original)
        case let .delete(conversationId, messageId), let .reportMessage(conversationId, messageId):
            if case .delete = self { try c.encode("delete", forKey: .type) } else { try c.encode("report_message", forKey: .type) }
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(messageId, forKey: .messageId)
        case let .reportMlsMessage(conversationId, messageId, senderId, text):
            try c.encode("report_message", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(messageId, forKey: .messageId)
            try c.encode(senderId, forKey: .senderId)
            try c.encode(text, forKey: .text)
        case let .lanScan(start):
            try c.encode("lan_scan", forKey: .type)
            try c.encode(start ? "start" : "stop", forKey: .action)
        case let .dmOpen(serverUserId):
            try c.encode("dm_open", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
        case let .openFile(id, dir):
            try c.encode("open_file", forKey: .type)
            try c.encode(id, forKey: .id)
            try c.encode(dir, forKey: .dir)
        case let .fileLink(url):
            try c.encode("file_link", forKey: .type)
            try c.encode(url, forKey: .url)
        case let .discordOpen(path):
            try c.encode("discord_open", forKey: .type)
            try c.encode(path, forKey: .path)
        case let .discordPlan(channelId):
            try c.encode("discord_plan", forKey: .type)
            try c.encode(channelId, forKey: .channelId)
        case let .discordStart(conversationId, everything, dir):
            try c.encode("discord_start", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(everything, forKey: .everything)
            try c.encode(dir, forKey: .dir)
        case .discordStop:
            try c.encode("discord_stop", forKey: .type)
        case let .dmHistory(conversationId, from, older, through):
            try c.encode("dm_history", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encodeIfPresent(from, forKey: .from)
            try c.encode(older, forKey: .older)
            try c.encodeIfPresent(through, forKey: .through)
        case let .dmPictures(conversationId):
            try c.encode("dm_history", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(true, forKey: .pictures)
        case let .dmMode(conversationId, peer):
            try c.encode("dm_mode", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(peer, forKey: .peer)
        case let .dmSend(conversationId, id, text, replyTo, files):
            if !files.isEmpty { try c.encode(files, forKey: .files) }
            try c.encode("dm_send", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(id, forKey: .id)
            try c.encode(text, forKey: .text)
            try c.encodeIfPresent(replyTo, forKey: .replyTo)
        case let .dmChange(conversationId, kind, id, text, original):
            try c.encode("dm_send", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(DmChange(type: kind, id: id, text: text, original: original), forKey: .content)
        case let .reachable(ids):
            try c.encode("reachable", forKey: .type)
            try c.encode(ids, forKey: .ids)
        case .friends:
            try c.encode("friends", forKey: .type)
        case .unread:
            try c.encode("unread", forKey: .type)
        case let .friend(action, serverUserId):
            try c.encode("friend", forKey: .type)
            try c.encode(action, forKey: .action)
            try c.encode(serverUserId, forKey: .serverUserId)
        case let .friendConfirm(serverUserId):
            try c.encode("friend_confirm", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
        case let .messageRequest(conversationId, accept):
            try c.encode("message_request", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(accept, forKey: .accept)
        case let .unblock(serverUserId):
            try c.encode("unblock", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
        case let .userVolumes(serverUserId, percent):
            try c.encode("user_volumes", forKey: .type)
            try c.encodeIfPresent(serverUserId, forKey: .serverUserId)
            try c.encodeIfPresent(percent, forKey: .percent)
        case let .block(serverUserId):
            try c.encode("block", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
        case let .groupCreate(memberIds):
            try c.encode("group_create", forKey: .type)
            try c.encode(memberIds, forKey: .memberIds)
        case let .groupRename(conversationId, name):
            try c.encode("group_update", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(name, forKey: .name)
        case let .groupAdd(conversationId, serverUserId):
            try c.encode("group_add", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(serverUserId, forKey: .serverUserId)
        case let .groupLeave(conversationId):
            try c.encode("group_leave", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .groupSend(conversationId, id, text, plaintextOk, replyTo, files):
            if !files.isEmpty { try c.encode(files, forKey: .files) }
            try c.encode("group_send", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(id, forKey: .id)
            try c.encode(text, forKey: .text)
            try c.encode(plaintextOk, forKey: .plaintextOk)
            try c.encodeIfPresent(replyTo, forKey: .replyTo)
        case let .voiceJoin(channelId, mic, session):
            try c.encode("voice_join", forKey: .type)
            try c.encode(channelId, forKey: .channelId)
            try c.encodeIfPresent(mic, forKey: .mic)
            try c.encodeIfPresent(session, forKey: .session)
        case .voiceLeave:
            try c.encode("voice_leave", forKey: .type)
        case let .voiceMute(muted, deafened):
            try c.encode("voice_mute", forKey: .type)
            try c.encode(muted, forKey: .muted)
            try c.encode(deafened, forKey: .deafened)
        case let .videoWatch(user, track, on):
            try c.encode("video_watch", forKey: .type)
            try c.encode(user, forKey: .user)
            try c.encode(track, forKey: .track)
            try c.encode(on, forKey: .on)
        case let .camera(on):
            try c.encode("camera", forKey: .type)
            try c.encode(on, forKey: .on)
        case let .screen(on):
            try c.encode("screen", forKey: .type)
            try c.encode(on, forKey: .on)
        case let .callRing(conversationId):
            try c.encode("call_ring", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .callDecline(conversationId):
            try c.encode("call_decline", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .callCancel(conversationId):
            try c.encode("call_cancel", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case .profile:
            try c.encode("profile", forKey: .type)
        case .account:
            try c.encode("account", forKey: .type)
        case let .accountSignIn(device, platform, register, issuer, identityService, accounts):
            try c.encode("account_sign_in", forKey: .type)
            try c.encode(device, forKey: .device)
            try c.encode(platform, forKey: .platform)
            try c.encode(register, forKey: .register)
            try c.encodeIfPresent(issuer, forKey: .issuer)
            try c.encodeIfPresent(identityService, forKey: .identityService)
            try c.encodeIfPresent(accounts, forKey: .accounts)
        case let .accountCallback(url):
            try c.encode("account_callback", forKey: .type)
            try c.encode(url, forKey: .url)
        case .accountSignOut:
            try c.encode("account_sign_out", forKey: .type)
        case let .setNickname(nickname):
            try c.encode("set_nickname", forKey: .type)
            try c.encode(nickname, forKey: .nickname)
        case let .theme(id):
            try c.encode("theme", forKey: .type)
            try c.encodeIfPresent(id, forKey: .id)
        case .themePresets:
            try c.encode("theme_presets", forKey: .type)
        case .dmThemes:
            try c.encode("dm_themes", forKey: .type)
        case let .dmArt(key, width, height, host, saving):
            try c.encode("dm_art", forKey: .type)
            try c.encode(key, forKey: .key)
            try c.encode(width, forKey: .width)
            try c.encode(height, forKey: .height)
            try c.encodeIfPresent(host, forKey: .host)
            try c.encode(saving, forKey: .saving)
        case let .themeStore(dir, previews):
            try c.encode("theme_store", forKey: .type)
            try c.encodeIfPresent(previews, forKey: .previews)
            try c.encode(dir, forKey: .dir)
        case let .dmThemeSet(conversationId, id):
            try c.encode("dm_theme_set", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encodeIfPresent(id, forKey: .id)
        case let .themeMake(pair, pick):
            try c.encode("theme_make", forKey: .type)
            try c.encode(pick, forKey: .pick)
            try pair.encode(to: encoder)
        case let .themeTurn(path, dark):
            try c.encode("theme_turn", forKey: .type)
            try c.encode(path, forKey: .path)
            try c.encode(dark ? "dark" : "light", forKey: .to)
        case let .themeWear(conversationId, pair, pick):
            try c.encode("theme_wear", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(pick, forKey: .pick)
            try pair.encode(to: encoder)
        case let .themeRead(input):
            try c.encode("theme_read", forKey: .type)
            try c.encode(input, forKey: .input)
        case let .themeSave(input, name):
            try c.encode("theme_save", forKey: .type)
            try c.encode(input, forKey: .input)
            try c.encode(name, forKey: .name)
        case let .themeDelete(id):
            try c.encode("theme_delete", forKey: .type)
            try c.encode(id, forKey: .id)
        case let .themeEditor(id, appearance):
            try c.encode("theme_editor", forKey: .type)
            try c.encodeIfPresent(id, forKey: .id)
            try c.encode(appearance, forKey: .appearance)
        case let .themeEdit(id, appearance, kind, key, value):
            try c.encode("theme_edit", forKey: .type)
            try c.encodeIfPresent(id, forKey: .id)
            try c.encode(appearance, forKey: .appearance)
            try c.encode(kind, forKey: .kind)
            try c.encode(key, forKey: .key)
            try c.encode(value, forKey: .value)
        case let .setPicture(path, mime):
            try c.encode("set_picture", forKey: .type)
            try c.encode(path, forKey: .path)
            try c.encode(mime, forKey: .mime)
        case let .owl(nickname, px):
            try c.encode("owl", forKey: .type)
            try c.encode(nickname, forKey: .nickname)
            try c.encode(px, forKey: .px)
        case let .contactPrefs(messages, calls):
            try c.encode("contact_prefs", forKey: .type)
            try c.encode(messages, forKey: .messages)
            try c.encode(calls, forKey: .calls)
        case let .qr(text, px):
            try c.encode("qr", forKey: .type)
            try c.encode(text, forKey: .text)
            try c.encode(px, forKey: .px)
        case .seedWords:
            try c.encode("seed_words", forKey: .type)
        case let .seedRestore(words, hosts):
            try c.encode("seed_restore", forKey: .type)
            try c.encode(words, forKey: .words)
            try c.encode(hosts, forKey: .hosts)
        case let .seedNew(hosts):
            try c.encode("seed_new", forKey: .type)
            try c.encode(hosts, forKey: .hosts)
        case .dmDevices:
            try c.encode("dm_devices", forKey: .type)
        case let .dmDeviceRemove(deviceId):
            try c.encode("dm_device_remove", forKey: .type)
            try c.encode(deviceId, forKey: .deviceId)
        case let .dmAsk(conversationId, action, peer):
            try c.encode("dm_ask", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(action, forKey: .action)
            try c.encode(peer, forKey: .peer)
        case let .dmCodes(peer, name, match):
            try c.encode("dm_codes", forKey: .type)
            try c.encode(peer, forKey: .peer)
            try c.encodeIfPresent(name, forKey: .name)
            try c.encodeIfPresent(match, forKey: .match)
        case let .approveDeny(askId):
            try c.encode("approve_deny", forKey: .type)
            try c.encode(askId, forKey: .askId)
        case let .linkStart(relay, name, app, platform, hosts, anyway):
            try c.encode("link_start", forKey: .type)
            try c.encode(relay, forKey: .relay)
            try c.encode(name, forKey: .name)
            try c.encode(app, forKey: .app)
            try c.encode(platform, forKey: .platform)
            try c.encode(hosts, forKey: .hosts)
            try c.encode(anyway, forKey: .anyway)
        case let .linkCommitted(ok):
            try c.encode("link_committed", forKey: .type)
            try c.encode(ok, forKey: .ok)
        case let .linkReady(devices):
            try c.encode("link_ready", forKey: .type)
            try c.encode(devices, forKey: .devices)
        case let .linkJoined(count):
            try c.encode("link_joined", forKey: .type)
            try c.encode(count, forKey: .count)
        case let .linkHistoryKept(ok):
            try c.encode("link_history_kept", forKey: .type)
            try c.encode(ok, forKey: .ok)
        case let .linkStop(reason):
            try c.encode("link_stop", forKey: .type)
            try c.encode(reason, forKey: .reason)
        case .linkMatch:
            try c.encode("link_match", forKey: .type)
        case let .approveStart(relay, code, qr):
            try c.encode("approve_start", forKey: .type)
            try c.encode(relay, forKey: .relay)
            try c.encodeIfPresent(code, forKey: .code)
            try c.encodeIfPresent(qr, forKey: .qr)
        case let .scan(text, want):
            try c.encode("scan", forKey: .type)
            try c.encode(text, forKey: .text)
            try c.encode(want, forKey: .want)
        case let .approve(servers, name):
            try c.encode("approve", forKey: .type)
            try c.encode(servers, forKey: .servers)
            try c.encode(name, forKey: .name)
        case let .approveStop(reason):
            try c.encode("approve_stop", forKey: .type)
            try c.encode(reason, forKey: .reason)
        case let .serverSetting(key, text):
            try c.encode("server_setting", forKey: .type)
            try c.encode(key, forKey: .key)
            try c.encode(text, forKey: .value)
        case let .settingsPage(value):
            try c.encode("settings_page", forKey: .type)
            try c.encode(value, forKey: .value)
        case let .answer(command):
            var plain = encoder.container(keyedBy: AnyKey.self)
            for (key, value) in command { try plain.encode(value, forKey: AnyKey(stringValue: key)) }
        case let .serverSwitch(key, on):
            try c.encode("server_setting", forKey: .type)
            try c.encode(key, forKey: .key)
            try c.encode(on, forKey: .value)
        case .serverSettings:
            try c.encode("server_settings", forKey: .type)
        case .invites:
            try c.encode("invites", forKey: .type)
        case let .inviteCreate(draft):
            try draft.encode(to: encoder)
            try c.encode("invite_create", forKey: .type)
        case let .inviteRevoke(code):
            try c.encode("invite_revoke", forKey: .type)
            try c.encode(code, forKey: .code)
        case .bans:
            try c.encode("bans", forKey: .type)
        case let .unban(grytUserId):
            try c.encode("unban", forKey: .type)
            try c.encode(grytUserId, forKey: .grytUserId)
        case let .memberActions(serverUserId):
            try c.encode("member_actions", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
        case let .kick(serverUserId, reason):
            try c.encode("kick", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
            try c.encode(reason, forKey: .reason)
        case let .ban(serverUserId, name, phrase, duration, reason, deleteContent):
            try c.encode("ban", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
            try c.encode(name, forKey: .name)
            try c.encode(phrase, forKey: .phrase)
            try c.encode(duration, forKey: .duration)
            try c.encode(reason, forKey: .reason)
            try c.encode(deleteContent, forKey: .deleteContent)
        case let .serverMute(serverUserId, muted):
            try c.encode("server_mute", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
            try c.encode(muted, forKey: .muted)
        case let .serverDeafen(serverUserId, deafened):
            try c.encode("server_deafen", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
            try c.encode(deafened, forKey: .deafened)
        case let .voiceDisconnect(serverUserId):
            try c.encode("voice_disconnect", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
        case let .reportUser(serverUserId, reason):
            try c.encode("report_user", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
            try c.encode(reason, forKey: .reason)
        case .memberRoles:
            try c.encode("member_roles", forKey: .type)
        case let .memberRole(serverUserId, role, add):
            try c.encode("member_role", forKey: .type)
            try c.encode(serverUserId, forKey: .serverUserId)
            try c.encode(role, forKey: .role)
            try c.encode(add, forKey: .add)
        case let .pushRegister(token, relay, sandbox):
            try c.encode("push_register", forKey: .type)
            try c.encode(token, forKey: .token)
            try c.encodeIfPresent(relay, forKey: .relay)
            try c.encode(sandbox, forKey: .sandbox)
        case let .pushPresence(background):
            try c.encode("push_presence", forKey: .type)
            try c.encode(background, forKey: .background)
        case let .pushOpen(tag, blob):
            try c.encode("push_open", forKey: .type)
            try c.encode(tag, forKey: .tag)
            try c.encode(blob, forKey: .blob)
        case let .pushUnregister(relay):
            try c.encode("push_unregister", forKey: .type)
            try c.encodeIfPresent(relay, forKey: .relay)
        case let .pushLeave(relay):
            try c.encode("push_leave", forKey: .type)
            try c.encodeIfPresent(relay, forKey: .relay)
        case .notifyPrefs: try c.encode("notify_prefs", forKey: .type)
        case let .dmFind(query):
            try c.encode("dm_find", forKey: .type)
            try c.encode(query, forKey: .query)
        case let .notices(utcOffset, servers):
            try c.encode("notices", forKey: .type)
            try c.encode(utcOffset, forKey: .utcOffset)
            try c.encode(servers, forKey: .servers)
        case .noticesSeen: try c.encode("notices_seen", forKey: .type)
        case .ownerTourSeen: try c.encode("owner_tour_seen", forKey: .type)
        case .noticesClear: try c.encode("notices_clear", forKey: .type)
        case let .noticesRead(host, conversationId, kind):
            try c.encode("notices_read", forKey: .type)
            try c.encodeIfPresent(kind, forKey: .kind)
            try c.encodeIfPresent(host, forKey: .host)
            try c.encodeIfPresent(conversationId, forKey: .conversationId)
        case let .notifySet(host, level):
            try c.encode("notify_set", forKey: .type)
            try c.encodeIfPresent(host, forKey: .host)
            try c.encodeIfPresent(level, forKey: .level)
        case let .notifyConversation(host, id, level):
            try c.encode("notify_set", forKey: .type)
            try c.encode(host, forKey: .host)
            try c.encode(id, forKey: .conversationId)
            try c.encodeIfPresent(level, forKey: .level)
        case let .notifyDmText(on):
            try c.encode("notify_set", forKey: .type)
            try c.encode(on, forKey: .dmText)
        case let .notifySound(ringtone, id):
            try c.encode("notify_set", forKey: .type)
            try c.encode(id, forKey: ringtone ? .ringtone : .messageSound)
        case let .report(send, draft):
            try c.encode(send ? "report_send" : "report_form", forKey: .type)
            try draft.encode(to: encoder)
        case let .micTest(on, mic):
            try c.encode("mic_test", forKey: .type)
            try c.encode(on, forKey: .on)
            try c.encodeIfPresent(mic, forKey: .mic)
        case let .linkPreview(url, conversationId, hosts, theme, open):
            try c.encode("link_preview", forKey: .type)
            try c.encode(hosts, forKey: .hosts)
            try c.encodeIfPresent(theme, forKey: .theme)
            try c.encode(open, forKey: .open)
            try c.encode(url, forKey: .url)
            try c.encode(conversationId, forKey: .conversationId)
        case let .memberCard(memberId, width, cardHeight, scale, light, surface):
            try c.encode("member_card", forKey: .type)
            try c.encode(memberId, forKey: .memberId)
            try c.encode(width, forKey: .width)
            try c.encodeIfPresent(cardHeight, forKey: .cardHeight)
            try c.encode(scale, forKey: .scale)
            try c.encode(light, forKey: .light)
            try c.encode(surface, forKey: .surface)
        }
    }
}

public struct InviteDraft: Encodable, Sendable, Equatable {
    public var infinite = false
    public var maxUses = "1"
    public var expiresInHours = ""
    public var customCode = ""
    public var note = ""
    public var grantsRole = ""
    public init() {}
    private enum CodingKeys: String, CodingKey {
        case infinite, note
        case maxUses = "max_uses"
        case expiresInHours = "expires_in_hours"
        case customCode = "custom_code"
        case grantsRole = "grants_role"
    }
}

public struct SettingsPage: Decodable, Sendable, Equatable {
    public let value: String
    public let label: String
}

public struct SettingsTab: Decodable, Sendable, Equatable {
    public let value: String
    public let label: String
    public let pages: [SettingsPage]
}

public struct Rights: Decodable, Sendable, Equatable {
    public let role: String
    public let owner: Bool
    public let permissions: [String]?
    public let tabs: [SettingsTab]
    public let forms: [SettingsForm]
    public var agreeFirst: AgreeFirst? = nil
}

extension Channel {
    // A folder has permissions like a channel's.
    public init(folder id: String, name: String) { self.init(id: id, name: name, kind: "folder", may: nil) }
}

// The rules page to agree to before writing anywhere on the server.
public struct AgreeFirst: Decodable, Sendable, Equatable {
    public let channelId: String
    public let pageId: String
}

public struct ServerOverview: Decodable, Sendable, Equatable {
    public let name: String
    public let messageCount: Int?
    public let join: String
    public let link: String
    public let look: ServerLook
    public let pages: [SettingsForm]
}

private struct AnyKey: CodingKey {
    let stringValue: String
    var intValue: Int? { nil }
    init(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { nil }
}

// A page of settings as the core describes it, so both phones draw the same one.
public struct SettingsForm: Decodable, Sendable, Equatable, Identifiable {
    public struct Section: Decodable, Sendable, Equatable {
        public let title: String
        public let parts: [Part]
        public let cards: [Card]?
        // Which tab it's under, and whether its parts stand on the page without a card.
        public let tab: String?
        public let bare: Bool?
        // A line beside the title, between the kinds in a long list.
        public let rule: Bool?
    }
    // What's being changed, drawn above everything the way others see it.
    public struct Preview: Decodable, Sendable, Equatable {
        public let kind: String
        public let id: String?
        public let text: String?
        public let png: String?
        public let picture: String?
    }
    public struct Tab: Decodable, Sendable, Equatable {
        public let value: String
        public let label: String
        public let preview: Preview?
        // Titles further down to go straight to.
        public let jump: [String]?
    }
    // Something that waits for an answer, or happened.
    public struct Card: Decodable, Sendable, Equatable, Identifiable {
        public struct Line: Decodable, Sendable, Equatable {
            public let text: String?
            public let note: String?
        }
        public struct Confirm: Decodable, Sendable, Equatable {
            public let title: String
            public let text: String
            public let label: String
        }
        public struct Action: Decodable, Sendable, Equatable {
            public let label: String
            public let danger: Bool
            public let command: [String: String]
            public let confirm: Confirm?
            public let plain: Bool?
        }
        public struct Face: Decodable, Sendable, Equatable {
            public let url: String?
            public let letter: String
        }
        public let id: String
        public let title: String
        public let face: Face?
        public let by: String?
        public let at: String?
        public let chips: [String]
        public let lines: [Line]
        public let parts: [Part]?
        public let files: [MessageFile]?
        public let actions: [Action]
    }
    public struct Part: Decodable, Sendable, Equatable {
        public let kind: String
        public let key: String?
        public let label: String?
        public let text: String?
        public let on: Bool?
        public let value: String?
        public let placeholder: String?
        public let options: [Option]?
        // Sent with "on" or "value" when this isn't one of the server's own settings.
        public let command: [String: String]?
        public let confirm: Card.Confirm?
        public let danger: Bool?
        public let min: Int?
        public let max: Int?
        public let step: Int?
        public let unit: String?
        public let columns: Int?
        public let limit: Int?
        // Sent on every key, for a page that shows it at once.
        public let live: Bool?
        // What picking no colour is called, where that's a choice.
        public let none: String?
        public let more: String?
        public let emoji: String?
        public let dot: String?
        public let picture: String?
        public let png: String?
        public let problem: String?
        // Takes this row out of a list.
        public let drop: [String: String]?
        // What a group folds away.
        public let parts: [Part]?
    }
    public struct Option: Decodable, Sendable, Equatable {
        public let value: String
        public let label: String
        public let png: String?
        public let glyph: String?
        public let emoji: String?
        public let picture: String?
    }
    public let value: String
    public let label: String
    public let hint: String
    public let sections: [Section]
    public let tabs: [Tab]?
    public let preview: Preview?
    public let top: Card.Action?
    public let foot: [Card.Action]?
    public let menu: [Card.Action]?
    public var id: String { value }
}

public struct ServerLook: Codable, Sendable, Equatable {
    public let banner: String?
    public let video: String?
    public let colour: String?
    public let ink: String?
}

public struct Invite: Decodable, Sendable, Equatable, Identifiable {
    public let code: String
    public let line: String
    public let note: String?
    public let revoked: Bool
    public let link: String
    public var id: String { code }
}

public struct RoleName: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    public let name: String
}

public struct InviteList: Decodable, Sendable, Equatable {
    public let intro: String
    public let invites: [Invite]
    public let roles: [RoleName]
}

public struct Ban: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    public let nickname: String?
    public let reason: String?
    public let by: String
    public let createdMs: Double?
    public let expiresMs: Double?
}

public struct MemberAction: Decodable, Sendable, Equatable {
    public let kind: String
    public let label: String
    public let danger: Bool
    public let on: Bool?
}

public struct HeldRoles: Decodable, Sendable, Equatable {
    public let id: String
    public let roles: [String]
}

public struct ServerRole: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let rank: Int
    public let color: String?
}

public struct LinkedDevice: Encodable, Sendable, Equatable {
    public let host: String
    public let deviceId: String
    public init(host: String, deviceId: String) { (self.host, self.deviceId) = (host, deviceId) }
    private enum CodingKeys: String, CodingKey { case host, deviceId = "device_id" }
}

public struct ApprovedServer: Encodable, Sendable, Equatable {
    public let host: String
    public let name: String
    public let secure: Bool?
    public let nickname: String?
    public init(host: String, name: String, secure: Bool?, nickname: String? = nil) { (self.host, self.name, self.secure, self.nickname) = (host, name, secure, nickname) }
}

public struct PairedServer: Decodable, Sendable, Equatable {
    public let host: String
    public let name: String
    public let scheme: String?
}

public struct PairingEmoji: Decodable, Sendable, Equatable {
    public let emoji: String
    public let name: String
}

// One line of the list both devices show while they link.
public struct LinkStep: Decodable, Sendable, Equatable {
    public enum State: String, Decodable, Sendable { case done, now, next }
    public let title: String
    public let detail: String?
    public let state: State
    public let share: Double?
}

public struct PairingDevice: Decodable, Sendable, Equatable {
    public let name: String
    public let app: String
    public let platform: String
}

public struct DmCodes: Decodable, Sendable, Equatable {
    public let peer: String
    public let code: String?
    public let comparedAt: Double?
    public let note: String?
}

public struct NoticeAction: Decodable, Sendable, Equatable {
    public let label: String
    public let action: String
}

public struct ApproveAsk: Decodable, Sendable, Equatable {
    public let askId: String
    public let title: String
    public let body: String
    public let approve: String
    public let notMe: String
    public let notMeTitle: String
    public let notMeBody: String
}

public struct Pairing: Decodable, Sendable, Equatable {
    public let phase: String
    public let qr: String?
    public let code: String?
    public let emoji: [PairingEmoji]?
    public let servers: [PairedServer]?
    public let from: String?
    public let reason: String?
    public let text: String?
    public let near: String?
    public let url: String?
    public let device: PairingDevice?
}

public struct OwnDevice: Decodable, Sendable, Equatable, Identifiable {
    public let deviceId: String
    public let name: String?
    public let thisDevice: Bool
    public var id: String { deviceId }
}

public struct LanServer: Decodable, Sendable, Equatable, Identifiable {
    public let name: String
    public let host: String
    public let port: Int
    public let addr: String
    public let version: String?
    public let serverId: String?
    public var id: String { addr }
}

public struct Channel: Decodable, Sendable, Equatable {
    public let id: String
    public let name: String
    public let kind: String
    public let may: [String]?
    public var forum: Bool? = nil
    public var readme: Bool? = nil
    public var tags: [ForumTag]? = nil
    public var description: String? = nil
    // chat, voice, forum, automated or readme. `kind` is only text or voice.
    public var type: String? = nil
    // SVG path data in a 256 box: the channel's own icon, or its kind's.
    public var glyph: String? = nil
    public var tint: String? = nil
    public var tintLight: String? = nil
    public var locked: Bool? = nil
    public var textInVoice: Bool? = nil
    public var badges: [ChannelBadge]? = nil
    public var poster: String? = nil
}

public struct ChannelBadge: Decodable, Sendable, Equatable {
    public let label: String
    public var glyph: String? = nil
}

public struct ChannelKind: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    public let label: String
    public let hint: String
    public let glyph: String
}

public struct ChannelPoster: Decodable, Sendable, Equatable {
    public let channelId: String
    public let layout: String
    public let label: String
    public let words: Bool
    public let ink: String
    public let shade: Double
    public let png: String?
    public let picture: String?
    public let mark: String?
}

public struct SearchHit: Decodable, Sendable, Equatable, Identifiable {
    public let conversationId: String
    public let messageId: String
    public let snippet: String
    public let senderId: String
    public let name: String?
    public let createdAt: String
    public let threadId: String?
    public var id: String { messageId }
}

public enum HistoryPage: String, Sendable { case older, newer, around, present }

// Where a jump to a message that isn't loaded ended up: "window", "missing" or "unsupported".
public struct OpenAt: Decodable, Sendable, Equatable {
    public let messageId: String
    public let result: String
}

public struct SearchTab: Decodable, Sendable, Equatable {
    public let hits: [SearchHit]
    public let total: Int
    public let loading: Bool
    public let error: String?
}

public struct ReactionView: Decodable, Sendable, Equatable, Identifiable {
    public let src: String
    public let count: Int
    public let mine: Bool
    public let people: [ReactionPerson]
    public let label: String
    public var id: String { src }
}

public struct EmojiItem: Decodable, Sendable, Equatable {
    public let e: String
    public let n: String
    public let u: String?

    public init(e: String, n: String, u: String?) { (self.e, self.n, self.u) = (e, n, u) }
}

public struct MentionCandidate: Decodable, Sendable, Equatable {
    public let kind: String
    public let id: String
    public let name: String
    public let tag: String?
    public let hint: String?
    public let insert: String
}

public struct CustomEmoji: Decodable, Sendable, Equatable {
    public let name: String
    public let url: String
}

public struct EmojiGroup: Decodable, Sendable, Equatable {
    public let label: String
    public let items: [EmojiItem]
}

public struct ReactionPerson: Decodable, Sendable, Equatable {
    public let id: String
    public let name: String
}

public struct PollRole: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public var color: String? = nil
}

public struct ForumTag: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public var emoji: String? = nil
    public var color: String? = nil
}

public struct ForumView: Decodable, Sendable, Equatable {
    public struct Filter: Decodable, Sendable, Equatable, Identifiable {
        public let key: String
        public let label: String
        public let count: Int
        public let on: Bool
        public var id: String { key }
    }
    public struct Topic: Decodable, Sendable, Equatable, Identifiable {
        public let threadId: String
        public let rootMessageId: String
        public let conversationId: String
        public let createdBy: String
        public let title: String
        public var preview: String? = nil
        public let status: String
        public let tags: [String]
        public var answerMessageId: String? = nil
        public let replyCount: Int
        public let by: String
        public let line: String
        public var when: String? = nil
        public var id: String { threadId }
    }
    public var conversationId: String? = nil
    public let loading: Bool
    public let empty: Bool
    public let filters: [Filter]
    public let picked: [String]
    public let topics: [Topic]
    public let creating: Bool
    public var error: String? = nil
    public var created: Bool? = nil
}

public struct ReadmeView: Decodable, Sendable, Equatable {
    public struct Banner: Decodable, Sendable, Equatable {
        public let url: String
        public let video: Bool
    }
    public struct Turn: Decodable, Sendable, Equatable {
        public var id: String? = nil
        public let title: String
    }
    public struct Rule: Decodable, Sendable, Equatable {
        public let title: Message
        public var about: Message? = nil
    }
    public struct Part: Decodable, Sendable, Equatable {
        public let kind: String
        public var message: Message? = nil
        public var rules: [Rule]? = nil
    }
    public struct Page: Decodable, Sendable, Equatable, Identifiable {
        public let id: String
        public let title: String
        public let rules: Bool
        public let loading: Bool
        public let unpublished: Bool
        public var about: String? = nil
        public let must: Bool
        public var banner: Banner? = nil
        public var by: String? = nil
        public let parts: [Part]
        public var before: Turn? = nil
        public var after: Turn? = nil
        public let last: Bool
        public var settings: SettingsForm.Section? = nil
    }
    public let conversationId: String
    public let front: Bool
    public let mayEdit: Bool
    public var banner: Banner? = nil
    public let pages: [Page]
    public var settings: SettingsForm.Section? = nil
}

// What happened to the page being edited. Which fields come depends on the kind.
public struct ReadmeNews: Decodable, Sendable, Equatable {
    public let type: String
    public var pageId: String? = nil
    public var title: String? = nil
    public var text: String? = nil
    public var others: [String]? = nil
    public var names: [String]? = nil
    public var message: String? = nil
    public var rules: Bool? = nil
    public var mayChangeKind: Bool? = nil
}

extension ForumView.Topic {
    public var summary: ThreadSummary {
        ThreadSummary(threadId: threadId, rootMessageId: rootMessageId, conversationId: conversationId, title: title, createdBy: createdBy, status: status, replyCount: replyCount, tags: tags, answerMessageId: answerMessageId)
    }
}

public struct Member: Decodable, Sendable, Equatable {
    public let id: String
    public let name: String
    public let presence: String
    public let picture: String?
    public var color: String? = nil
    public var colorLight: String? = nil
    public var banner: String? = nil
    public var bannerVideo: String? = nil
    public var tag: String? = nil
    public var voiceChannel: String? = nil
}

public struct CardFill: Decodable, Sendable, Equatable {
    public let from: String
    public let to: String
    public let angle: Double
}

public struct CardLook: Decodable, Sendable, Equatable {
    public struct Band: Decodable, Sendable, Equatable {
        public let colour: String
        public let ink: String?
    }
    public struct Button: Decodable, Sendable, Equatable {
        public let bg: String
        public let fg: String
    }
    public let full: Bool
    public let card: CardFill?
    public let text: String?
    public let muted: String?
    public let banner: CardFill
    public let patternOnCard: Bool
    public let patternInFront: Bool
    public let fade: String
    public let band: Band?
    public let accent: String
    public let pip: String?
    public let button: Button
}

public struct CardGame: Decodable, Sendable, Equatable {
    public struct Party: Decodable, Sendable, Equatable {
        public let size: Int
        public let max: Int?
        public let text: String
    }
    public struct Link: Decodable, Sendable, Equatable {
        public let label: String
        public let href: String
        public let host: String
    }
    public let heading: String
    public let name: String
    public let details: String?
    public let state: String?
    public let startedAt: Int64?
    public let icon: String?
    public let party: Party?
    public let links: [Link]
}

public struct MemberCardArt: Decodable, Sendable, Equatable {
    public let memberId: String
    public let look: CardLook
    public let owl: String
    public let bannerHeight: Double
    public let bannerPng: String?
    public let patternPng: String?
    public let cardPatternPng: String?
    public let bio: String?
    public let pronouns: String?
    public let statusLine: String?
    public let game: CardGame?
    public var picture: String? = nil
    public var banner: String? = nil
    public var bannerVideo: String? = nil
}

public struct Message: Decodable, Sendable, Equatable {
    public let conversationId: String
    public let messageId: String
    public let senderId: String?
    public let nickname: String?
    public let text: String
    public let sealedNote: String?
    public var links: [String]?
    public let createdAt: String?
    public var notice: Notice? = nil
    public var blocks: [MdBlock]? = nil
    public var files: [MessageFile]? = nil
    public var replyTo: String? = nil
    public var quote: String? = nil
    public var edited: Bool? = nil
    public var sealed: String? = nil
    public var draft: String? = nil
    public var importedFrom: String? = nil
    public var sharedBy: String? = nil
    public var sharedName: String? = nil
    public var threadId: String? = nil
    public var poll: PollView? = nil
    public var reactions: [ReactionView]? = nil
    public var below: Bool? = nil
    public var placeholder: Bool? = nil
    public var bot: Bool? = nil
    public var senderPicture: String? = nil
    public var cards: [WebhookCard]? = nil

    public init(conversationId: String, messageId: String, senderId: String?, nickname: String?, text: String, sealedNote: String? = nil, links: [String]? = nil, createdAt: String? = nil, blocks: [MdBlock]? = nil, files: [MessageFile]? = nil, reactions: [ReactionView]? = nil) {
        (self.conversationId, self.messageId, self.senderId, self.nickname, self.text, self.sealedNote, self.links, self.createdAt, self.blocks, self.files, self.reactions) = (conversationId, messageId, senderId, nickname, text, sealedNote, links, createdAt, blocks, files, reactions)
    }
}

public struct WebhookCard: Decodable, Sendable, Equatable {
    public struct Field: Decodable, Sendable, Equatable {
        public let name: String
        public let value: String
    }
    public let title: String?
    public let url: String?
    public let color: String?
    public let author: String?
    public let authorUrl: String?
    public let blocks: [MdBlock]?
    public let fields: [Field]
    public let thumbnail: String?
    public let image: String?
    public let footer: String?
    public let timestamp: String?
}

public struct ThreadSummary: Decodable, Sendable, Equatable, Identifiable {
    public let threadId: String
    public let rootMessageId: String
    public var conversationId: String? = nil
    public var title: String? = nil
    public var createdBy: String? = nil
    public var status: String? = nil
    public var replyCount: Int? = nil
    public var locked: Bool? = nil
    public var tags: [String]? = nil
    public var answerMessageId: String? = nil
    public var lastMessageAt: String? = nil
    public var recentRepliers: [String]? = nil
    public var id: String { threadId }
}

extension ThreadSummary {
    public init(root: String) { self.init(threadId: root, rootMessageId: root) }
}

public struct ReportDraft: Encodable, Sendable {
    public let kind: String
    public var message = ""
    public let version: String?
    public let build: String?
    public let osVersion: String
    public let emulator: Bool
    public let width: Int
    public let height: Int
    public let scale: Double
    public let locale: String
    public let timezone: String
    public let connected: Bool?
    public let voice: Bool
    public let url: String?

    private enum CodingKeys: String, CodingKey {
        case kind, message, version, build, osVersion = "os_version", emulator, width, height, scale, locale, timezone, connected, voice, url
    }

    public init(kind: String, version: String?, build: String?, osVersion: String, emulator: Bool, width: Int, height: Int, scale: Double, locale: String, timezone: String, connected: Bool?, voice: Bool, url: String?) {
        (self.kind, self.version, self.build, self.osVersion, self.emulator, self.width, self.height) = (kind, version, build, osVersion, emulator, width, height)
        (self.scale, self.locale, self.timezone, self.connected, self.voice, self.url) = (scale, locale, timezone, connected, voice, url)
    }
}

public struct ReportForm: Decodable, Sendable, Equatable {
    public struct Line: Decodable, Sendable, Equatable {
        public let label: String
        public let value: String
    }
    public let title: String
    public let description: String
    public let placeholder: String
    public let send: String
    public let privacy: String
    public let attached: String
    public let lines: [Line]
    public let max: Int
    public let sentTitle: String
    public let sentBody: String
}

public struct OutgoingFile: Encodable, Sendable, Equatable {
    public let path: String
    public let name: String
    public let mime: String
    public var width: Int? = nil
    public var height: Int? = nil
    public var colours: [String?]? = nil
    // A voice message's length and its sound levels, 0 to 1.
    public var seconds: Double? = nil
    public var levels: [Double]? = nil
    public init(path: String, name: String, mime: String, width: Int? = nil, height: Int? = nil, colours: [String?]? = nil, seconds: Double? = nil, levels: [Double]? = nil) {
        (self.path, self.name, self.mime, self.width, self.height, self.colours, self.seconds, self.levels) = (path, name, mime, width, height, colours, seconds, levels)
    }
}

public struct PollView: Decodable, Sendable, Equatable {
    public let question: String
    public let multi: Bool
    public let results: Bool
    public let vote: Bool
    public var hint: String? = nil
    public let options: [PollOptionView]
    public let footer: String
    public let takeBack: Bool
    public var roles: String? = nil
}

public struct PollOptionView: Decodable, Sendable, Equatable {
    public let text: String
    public let picked: Bool
    public let pct: Int
    public let votes: String
    public let winner: Bool
    public var voters: String? = nil
    public let choices: [Int]
    public let label: String
}

public struct VoiceNote: Decodable, Sendable, Equatable {
    public let seconds: Int
    public let wave: [Double]
}

public struct MessageFile: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let state: String
    public let size: String
    public var width: Int? = nil
    public var height: Int? = nil
    public var blur: String? = nil
    public var url: String? = nil
    public var full: String? = nil
    public var sealed: Bool? = nil
    public var voice: VoiceNote? = nil
}

public struct MdBlock: Decodable, Sendable, Equatable {
    public let kind: String
    public let runs: [Span]
    public var rows: [[[Span]]]? = nil
    public var top: Double? = nil
}

public struct Span: Decodable, Sendable, Equatable {
    public let text: String
    public var style: String? = nil
    public var href: String? = nil
    public var channel: String? = nil
    public var host: String? = nil
    public var color: String? = nil
    public var colorLight: String? = nil
    public var bold: Bool? = nil
    public var italic: Bool? = nil
    public var strike: Bool? = nil
    public var code: Bool? = nil
}

public struct Notice: Decodable, Sendable, Equatable {
    public let channel: String?
    public let sender: String
    public let text: String
    public let sound: String

    public init(channel: String?, sender: String, text: String, sound: String) {
        (self.channel, self.sender, self.text, self.sound) = (channel, sender, text, sound)
    }
}

public struct LinkCard: Decodable, Sendable, Equatable {
    public let site: String
    public let title: String?
    public let subtitle: String?
    public let description: String?
    public let failure: String?
    public let image: String?
    public let imageAlt: String?
    public let ratio: Double
    public var blur: String? = nil
    public let thumbnail: Bool
    public let favicon: String?
    public let logo: [[OwlNumber]]?
    public let accent: String?
    public let accentLight: String?
    public let host: String
    public var ownImage: Bool? = nil
    public var player: LinkPlayerPlace? = nil
    public var kind: String? = nil
    public var ask: LinkAsk? = nil
    public var twitch: TwitchChannel? = nil
    public var invite: InviteLink? = nil
    public var theme: ThemeLink? = nil
}

public struct LinkAsk: Decodable, Sendable, Equatable {
    public let name, host, line, load, always: String
}

public struct TwitchChannel: Decodable, Sendable, Equatable {
    public let state, name: String
    public let tag, title, text, meta, metaPlaying, watching, avatar, banner, thumb, colour: String?
}

public struct InviteLink: Decodable, Sendable, Equatable {
    public struct View: Decodable, Sendable, Equatable {
        public let line: String
        public let main: String?
        public let go, open: Bool
    }

    public let host, code, name: String
    public let secure: Bool?
    public let loading: Bool
    public let gone, description, members, expires, icon, banner, colour: String?
    public let mine, theirs: View
}

public struct ThemeLink: Decodable, Sendable, Equatable {
    public struct Drawing: Decodable, Sendable, Equatable {
        public let bg: String
        public let shapes: [[OwlNumber]]
    }

    public let name, mine, theirs, anyone: String
    public let main, saved: String?
    public let using: Bool?
    public let dark, light: Drawing?
}

public struct LinkPlayerPlace: Decodable, Sendable, Equatable {
    public let src: String
    public var srcLight: String? = nil
    public var pageWidth: Int? = nil
    public let width: Int
    public let height: Int
}

public struct Blocked: Decodable, Sendable, Equatable {
    public let memberId: String
    public let reason: String
}

public struct Person: Decodable, Sendable, Equatable {
    public let id: String
    public let nickname: String?
    public var picture: String? = nil

    public init(id: String, nickname: String?) {
        (self.id, self.nickname) = (id, nickname)
    }
}

public struct Conversation: Decodable, Sendable, Equatable {
    public let id: String
    public let kind: String
    public let title: String
    public let name: String?
    public let lastMessageAt: String?
    // The last line this phone holds, "You: " first when it was yours.
    public var preview: String? = nil
    public let other: Person?
    public let members: [Person]
    // False on a server without conversation themes.
    public let themes: Bool
    public let theme: DmTheme?
    // Set while the other side hasn't let you write freely.
    public var request: Limits? = nil

    public struct Limits: Decodable, Sendable, Equatable {
        // Nil before the first message, which has to be text and no longer than max.
        public let hint: String?
        public let files: String
        public let max: Int
        public let tooLong: String
    }
}

public struct MessageRequest: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    // For a group, somebody in it under the group's name.
    public let person: Person
    public let group: Bool
    public let text: String?
}

// A conversation's look with every colour worked out by the core; tile and backdrop are keys for dmArt.
public struct DmLook: Decodable, Sendable, Equatable {
    public struct Pill: Decodable, Sendable, Equatable {
        public let color: String
        public let alpha: Double
    }
    public let sent: [String]
    public let screen: Bool
    public let sentInk: String
    public let received: String
    public let receivedInk: String
    public let background: [String]
    public let tile: String?
    public let backdrop: String?
    public let art: Bool
    public let picture: URL?
    public let wash: Double
    public let pill: Pill?
    public let surface: String
    public let tokens: [String: String]
}

public struct DmTheme: Decodable, Sendable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let light: DmLook
    public let dark: DmLook
}

// Two pictures as files on this device, each with a 64 by 64 copy of its RGBA for the core to look at.
public struct ThemePair: Encodable, Sendable, Equatable {
    public let light, dark: Data
    public let lightPath, darkPath: String
    public init(light: Data, dark: Data, lightPath: String, darkPath: String) { (self.light, self.dark, self.lightPath, self.darkPath) = (light, dark, lightPath, darkPath) }
    private enum CodingKeys: String, CodingKey { case light, dark, lightPath = "light_path", darkPath = "dark_path" }
}

public struct DmThemeSection: Decodable, Sendable, Equatable, Identifiable {
    public let note: String?
    public let over: String?
    public let title: String
    public let themes: [DmTheme]
    public var id: String { "\(themes.first?.id ?? "")/\(title)" }
}

public struct ThemeCollection: Decodable, Sendable, Equatable {
    public struct Entry: Decodable, Sendable, Equatable {
        public let id: String
        public let name: String
        public let note: String
        public let source: String?
        public let accent: String?
        public let link: String?
    }
    public let name: String
    public let note: String
    public let themes: [Entry]
}

public struct NotifyPrefs: Decodable, Sendable, Equatable {
    public let global: String
    public let servers: [String: String]
    public let conversations: [Conversation]
    public let dmText: Bool
    public let messageSound: String
    public let ringtone: String
    public let messageSounds: [Preset]
    public let ringtones: [Preset]

    public struct Preset: Decodable, Sendable, Equatable {
        public let id: String
        public let label: String
    }

    public struct Conversation: Decodable, Sendable, Equatable {
        public let host: String
        public let id: String
        public let level: String
    }

    public func level(_ host: String, _ id: String) -> String {
        conversations.first { $0.host == host && $0.id == id }?.level ?? "all"
    }
}

public struct ThemeEditor: Decodable, Sendable, Equatable {
    public struct Row: Decodable, Sendable, Equatable, Identifiable {
        public let kind: String
        public let key: String
        public let label: String
        public let value: String?
        public var id: String { "\(kind):\(key)" }
    }
    public struct Group: Decodable, Sendable, Equatable {
        public let title: String
        public let rows: [Row]
    }
    public let id: String?
    public let name: String
    public let appearance: String
    public let groups: [Group]
}

public struct Seat: Decodable, Sendable, Equatable {
    public let user: String
    public let name: String
    public let muted: Bool
    public let deafened: Bool
    public let camera: Bool
    public let shares: Int
}

public struct SidebarRow: Decodable, Sendable, Equatable, Identifiable {
    public struct Room: Decodable, Sendable, Equatable {
        public let id: String
        public let voice: [Seat]
    }
    public let id: String
    // channel, folder, separator or spacer.
    public let kind: String
    public let depth: Int
    public let parent: String?
    public let label: String?
    public let spacerHeight: Double?
    public let channel: Room?
    public let up: Bool?
    public let down: Bool?

    public init(id: String, channelId: String) {
        (self.id, kind, depth, parent, label, spacerHeight, channel, up, down) = (id, "channel", 0, nil, nil, nil, Room(id: channelId, voice: []), nil, nil)
    }
}

public struct CallSeat: Decodable, Sendable, Equatable {
    public let id: String
    public let muted: Bool
    public let deafened: Bool
}

public struct Ring: Decodable, Sendable, Equatable {
    public let conversationId: String
    public let from: Person
    public let expiresAt: Double

    public init(conversationId: String, from: Person, expiresAt: Double) {
        (self.conversationId, self.from, self.expiresAt) = (conversationId, from, expiresAt)
    }
}

public struct DirectMessage: Decodable, Sendable, Equatable {
    public let id: String
    public let senderId: String
    public let text: String
    public let createdAt: String?
    public var notice: Notice? = nil
    public var blocks: [MdBlock]? = nil
    public var files: [MessageFile]? = nil
    public var replyTo: String? = nil
    public var quote: String? = nil
    public var edited: Bool? = nil
    public var draft: String? = nil
    public var importedFrom: String? = nil
    public var sharedBy: String? = nil
    public var reactions: [ReactionView]? = nil
    public var links: [String]? = nil
}

public struct DmPage: Decodable, Sendable, Equatable {
    public let messages: [DirectMessage]
    // The ones answered in here that are further back.
    public let parents: [DirectMessage]
    public let pending: [WaitingMessage]
    public let hasOlder: Bool
    public let importers: [String]
}

public struct DiscordDm: Decodable, Sendable, Equatable, Identifiable {
    public let channelId: String
    public let name: String
    public var avatarUrl: String? = nil
    public let messages: Int
    public let files: Int
    public var id: String { channelId }
}

public struct DiscordProgress: Decodable, Sendable, Equatable {
    public struct Count: Decodable, Sendable, Equatable {
        public let done: Int
        public let total: Int
    }
    public let messages: Count
    public let downloaded: Count
    public let sent: Count
    public var finishesAt: Double? = nil
}

public struct DiscordDone: Decodable, Sendable, Equatable {
    public struct LeftOut: Decodable, Sendable, Equatable {
        public let name: String
        public var size: Double? = nil
    }
    public var messages: Int? = nil
    public var tooLarge: Int? = nil
    public var missing: Int? = nil
    public var leftOut: [LeftOut]? = nil
    public var error: String? = nil
}

public struct WaitingMessage: Decodable, Sendable, Equatable {
    public let id: String
    public let text: String
    public let createdAt: String?
    public var blocks: [MdBlock]? = nil
    public var replyTo: String? = nil
    public var quote: String? = nil
    public var links: [String]? = nil
}

private struct SentContent: Decodable {
    let type: String?
    let id: String?
    let text: String?
    let replyTo: String?
}

private struct DmChange: Encodable {
    let type: String
    let id: String
    let text: String?
    let original: String?
}

public enum Event: Decodable, Sendable, Equatable {
    case pong(id: Int?)
    case language
    case languages([LanguageOffer], settling: Bool)
    case error(String)
    case connecting
    case dropped(error: String, misses: Int, gaveUp: Bool)
    case crashed(error: String)
    case ready(server: String, me: String?)
    case channels([Channel], may: [String], pollRoles: [PollRole]?, kinds: [ChannelKind])
    case channelPoster(ChannelPoster)
    case quickReactions([String])
    case emojiPicker(custom: [EmojiItem], recent: [EmojiItem], groups: [EmojiGroup])
    case customEmojis([CustomEmoji])
    case emojiResults(query: String, items: [EmojiItem])
    case mentionCandidates(requestId: String, items: [MentionCandidate])
    case members([Member])
    case message(Message)
    case history(conversationId: String, messages: [Message], hasOlder: Bool, detached: Bool, openAt: OpenAt?)
    case openAt(OpenAt)
    case pins(conversationId: String, messages: [Message])
    case pinned(conversationId: String, messageId: String, pinned: Bool)
    case poll(conversationId: String, messageId: String, poll: PollView)
    case messageEdited(Message)
    case messageDeleted(conversationId: String, messageId: String)
    case messageReported(String)
    case mlsReports(Bool)
    case lanScan(state: String)
    case lanServer(LanServer)
    case lanServerGone(host: String, port: Int)
    case chatError(String?)
    case refused(message: String, error: String?, fatal: Bool, voice: Bool)
    case identityRefused(reason: String, message: String)
    case dms([Conversation])
    case dmFound(query: String, hits: [DmHit])
    case notices(Inbox)
    case ownerTour(seen: Bool)
    case dmHistory(conversationId: String, page: DmPage)
    case dmPictures(conversationId: String, files: [MessageFile])
    case dmMessage(conversationId: String, message: DirectMessage)
    case dmSent(conversationId: String, id: String, text: String?, createdAt: String?, blocks: [MdBlock]?, replyTo: String? = nil, quote: String? = nil, draft: String? = nil, links: [String]? = nil)
    case dmChange(conversationId: String, senderId: String?, kind: String, id: String, text: String?, blocks: [MdBlock]?, quote: String?, draft: String?, links: [String]? = nil)
    case dmWaiting(conversationId: String, id: String)
    case dmReactions(conversationId: String, id: String, reactions: [ReactionView])
    case typing(conversationId: String?, label: String?, threadId: String?, threadLabel: String?)
    case search(SearchTab)
    case dmFailed(conversationId: String, id: String, error: String?)
    case dmMode(conversationId: String, mode: String, reason: String?)
    case groupSent(conversationId: String, id: String)
    case groupPlaintext(conversationId: String, id: String, blocked: [Blocked])
    case reachable([String])
    case mlsReady(deviceId: String?)
    case mlsError(String)
    case mlsOtherIdentity(registered: Bool)
    case friends(confirmed: [Person], unconfirmed: [Person], incoming: [Person], outgoing: [Person])
    case blocks([Person])
    case messageRequests([MessageRequest])
    case sidebar([SidebarRow], hideMuted: Bool)
    case voiceGranted
    case voiceStarted(ok: Bool)
    case voiceReport(speaking: [String], micSpeaking: Bool)
    case voiceReconnecting
    case voiceResumed
    case voiceFailed(String)
    case voiceDropped(String?)
    case serverMute(muted: Bool, deafened: Bool)
    case callIncoming(Ring)
    case callRinging(Ring)
    case callWithdrawn(conversationId: String?, reason: String?, message: String?)
    case callError(String?)
    case callMembers(conversationId: String, people: [CallSeat])
    case profile(nickname: String)
    case pictureSaved(error: String?)
    case filesSent(conversationId: String, error: String?)
    case theme(id: String?, dark: [String: String], light: [String: String], chat: DmTheme?, error: String?)
    case themePresets([ThemeCollection], yours: [ThemeCollection.Entry])
    case themeRead(name: String?, swatches: [String?], error: String?)
    case themeSaved(id: String?, error: String?)
    case themeEditor(ThemeEditor, edited: Bool)
    case account(signedIn: Bool, email: String?, error: String?, needsApproval: Bool)
    case pushLeft
    case reportForm(ReportForm)
    case reportSent(error: String?)
    case accountSignIn(url: URL)
    case art(kind: String, key: String, png: Data?)
    case dmThemes([DmThemeSection], prompt: String)
    case themeMade(DmTheme?, leads: [[String]], error: String?)
    case themeTurned(path: String, ok: Bool)
    case themeWorn(error: String?)
    case dmArt(key: String, width: Int, height: Int, png: Data?, path: String?)
    case seedWords(String)
    case seedRestored(ok: Bool, message: String?)
    case backupUnreachable
    case scanned(want: String, ok: Bool, text: String?)
    case dmDevices([OwnDevice]?, message: String?)
    case dmDeviceRemoved(deviceId: String, message: String?)
    case dmDevicesChanged
    case dmNotice(conversationId: String, peer: String, text: String?, actions: [NoticeAction])
    case dmTold(String)
    case dmCodes(DmCodes)
    case approveAsk(ApproveAsk)
    case link(Pairing)
    case linkCommitting
    case linkCommit(servers: [PairedServer])
    case linkHistory
    case linkSteps([LinkStep])
    case approve(Pairing)
    case rights(Rights)
    case serverSettings(ServerOverview)
    case settingsPage(SettingsForm, toast: String?, done: String? = nil, open: String? = nil)
    case invites(InviteList)
    case bans(loaded: Bool, bans: [Ban])
    case memberActions(id: String, items: [MemberAction], report: Bool)
    case moderationDone(String)
    case reportUser(id: String, message: String)
    case memberRoles(roles: [ServerRole], held: [HeldRoles], mine: String)
    case pushPreview(PushOpened)
    case notifyPrefs(NotifyPrefs)
    case userVolumes([String: Int])
    case micLevel(db: Double, speaking: Bool)
    case linkPreview(url: String, card: LinkCard?)
    case memberCard(MemberCardArt)
    case fileOpened(id: String, path: String?)
    case fileLink(url: String, fresh: String?)
    case discordDms([DiscordDm], error: String?)
    case discordPlan(messages: Int, withFiles: Int, error: String?)
    case discordProgress(conversationId: String, DiscordProgress)
    case discordDone(conversationId: String?, DiscordDone)
    case dmImported(conversationId: String)
    case sound(String)
    case threads(kind: String, [ThreadSummary])
    case unread(Unread)
    case notifyMenu(NotifyMenu)
    case scope(ScopeView)
    case threadHistory(thread: ThreadSummary, root: Message?, messages: [Message], hasMore: Bool, older: Bool)
    case threadError(String)
    case forum(ForumView)
    case readme(ReadmeView)
    case readmeNews(ReadmeNews)
    case unknown(String)

    private enum Key: String, CodingKey {
        case needsApproval
        case type, id, message, error, misses, gaveUp, server, me, channels, members, messages, fatal, reason, conversationId, messageId, pinned, state, host, port, taken, may, draft
        case page, toast, done, open, conversations, pending, content, mode, ids, confirmed, unconfirmed, incoming, outgoing, blocked, hideMuted
        case kinds, rows, ok, speaking, micSpeaking, voice, muted, deafened, people, db
        case nickname, kind, key, png, words, devices, deviceId, servers, want, text, registered
        case bans, loaded, items, report, roles, held, mine, requestId
        case signedIn, email, url, path
        case dark, light, chat, collections, offers, settling, yours, swatches, name, editor, card, createdAt, sound, blocks, quote, senderId
        case dms, withFiles, links, peer, actions, fresh, requests
        case hasOlder, detached, openAt, hits, seen
        case sections, width, height, prompt, theme, leads, volumes
        case threads, thread, root, hasMore, older, poll, polls, pollRoles, list, custom, recent, groups, query, reactions, label, threadId, threadLabel
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        let type = try c.decode(String.self, forKey: .type)
        switch type {
        case "pong": self = .pong(id: try c.decodeIfPresent(Int.self, forKey: .id))
        case "error": self = .error(try c.decode(String.self, forKey: .message))
        case "connecting": self = .connecting
        case "dropped":
            self = .dropped(
                error: try c.decode(String.self, forKey: .error),
                misses: try c.decode(Int.self, forKey: .misses),
                gaveUp: try c.decode(Bool.self, forKey: .gaveUp)
            )
        case "crashed": self = .crashed(error: try c.decode(String.self, forKey: .error))
        case "ready": self = .ready(server: try c.decode(String.self, forKey: .server), me: try c.decodeIfPresent(String.self, forKey: .me))
        case "quick_reactions": self = .quickReactions(try c.decode([String].self, forKey: .list))
        case "custom_emojis": self = .customEmojis(try c.decode([CustomEmoji].self, forKey: .items))
        case "emoji_picker": self = .emojiPicker(custom: try c.decode([EmojiItem].self, forKey: .custom), recent: try c.decode([EmojiItem].self, forKey: .recent), groups: try c.decode([EmojiGroup].self, forKey: .groups))
        case "emoji_results": self = .emojiResults(query: try c.decode(String.self, forKey: .query), items: try c.decode([EmojiItem].self, forKey: .items))
        case "mention_candidates": self = .mentionCandidates(requestId: try c.decodeIfPresent(String.self, forKey: .requestId) ?? "", items: try c.decode([MentionCandidate].self, forKey: .items))
        case "channels":
            let polls = try c.decodeIfPresent(Bool.self, forKey: .polls) ?? false
            self = .channels(try c.decode([Channel].self, forKey: .channels), may: try c.decodeIfPresent([String].self, forKey: .may) ?? [], pollRoles: polls ? try c.decodeIfPresent([PollRole].self, forKey: .pollRoles) ?? [] : nil, kinds: try c.decodeIfPresent([ChannelKind].self, forKey: .kinds) ?? [])
        case "channel_poster": self = .channelPoster(try ChannelPoster(from: decoder))
        case "members": self = .members(try c.decode([Member].self, forKey: .members))
        case "message": self = .message(try Message(from: decoder))
        case "history": self = .history(conversationId: try c.decode(String.self, forKey: .conversationId), messages: try c.decode([Message].self, forKey: .messages), hasOlder: try c.decode(Bool.self, forKey: .hasOlder), detached: try c.decode(Bool.self, forKey: .detached), openAt: try c.decodeIfPresent(OpenAt.self, forKey: .openAt))
        case "open_at": self = .openAt(try OpenAt(from: decoder))
        case "message_edited": self = .messageEdited(try Message(from: decoder))
        case "message_deleted": self = .messageDeleted(conversationId: try c.decode(String.self, forKey: .conversationId), messageId: try c.decode(String.self, forKey: .messageId))
        case "message_reported": self = .messageReported(try c.decode(String.self, forKey: .message))
        case "mls_reports": self = .mlsReports(try c.decode(Bool.self, forKey: .taken))
        case "chat_error": self = .chatError(try c.decodeIfPresent(String.self, forKey: .message))
        case "pins": self = .pins(conversationId: try c.decode(String.self, forKey: .conversationId), messages: try c.decode([Message].self, forKey: .messages))
        case "poll": self = .poll(conversationId: try c.decode(String.self, forKey: .conversationId), messageId: try c.decode(String.self, forKey: .messageId), poll: try c.decode(PollView.self, forKey: .poll))
        case "pinned":
            self = .pinned(
                conversationId: try c.decode(String.self, forKey: .conversationId),
                messageId: try c.decode(String.self, forKey: .messageId),
                pinned: try c.decode(Bool.self, forKey: .pinned)
            )
        case "lan_scan": self = .lanScan(state: try c.decode(String.self, forKey: .state))
        case "lan_server": self = .lanServer(try LanServer(from: decoder))
        case "lan_server_gone": self = .lanServerGone(host: try c.decode(String.self, forKey: .host), port: try c.decode(Int.self, forKey: .port))
        case "refused":
            self = .refused(
                message: try c.decode(String.self, forKey: .message),
                error: try c.decodeIfPresent(String.self, forKey: .error),
                fatal: try c.decode(Bool.self, forKey: .fatal),
                voice: try c.decodeIfPresent(Bool.self, forKey: .voice) ?? false
            )
        case "identity_refused":
            self = .identityRefused(reason: try c.decode(String.self, forKey: .reason), message: try c.decode(String.self, forKey: .message))
        case "dms": self = .dms(try c.decode([Conversation].self, forKey: .conversations))
        case "dm_found": self = .dmFound(query: try c.decode(String.self, forKey: .query), hits: try c.decode([DmHit].self, forKey: .hits))
        case "owner_tour": self = .ownerTour(seen: try c.decode(Bool.self, forKey: .seen))
        case "notices": self = .notices(try Inbox(from: decoder))
        case "dm_history":
            self = .dmHistory(conversationId: try c.decode(String.self, forKey: .conversationId), page: try DmPage(from: decoder))
        case "dm_pictures":
            struct Row: Decodable { let files: [MessageFile] }
            self = .dmPictures(conversationId: try c.decode(String.self, forKey: .conversationId), files: try c.decode([Row].self, forKey: .messages).flatMap(\.files))
        case "search": self = .search(try c.decode(SearchTab.self, forKey: .messages))
        case "typing": self = .typing(conversationId: try c.decodeIfPresent(String.self, forKey: .conversationId), label: try c.decodeIfPresent(String.self, forKey: .label),
                                      threadId: try c.decodeIfPresent(String.self, forKey: .threadId), threadLabel: try c.decodeIfPresent(String.self, forKey: .threadLabel))
        case "dm_reactions": self = .dmReactions(conversationId: try c.decode(String.self, forKey: .conversationId), id: try c.decode(String.self, forKey: .id), reactions: try c.decode([ReactionView].self, forKey: .reactions))
        case "dm_message": self = .dmMessage(conversationId: try c.decode(String.self, forKey: .conversationId), message: try DirectMessage(from: decoder))
        case "dm_change", "dm_sent" where ["edit", "delete"].contains((try? c.decode(SentContent.self, forKey: .content))?.type ?? ""):
            let content = try c.decode(SentContent.self, forKey: .content)
            self = .dmChange(
                conversationId: try c.decode(String.self, forKey: .conversationId),
                senderId: type == "dm_change" ? try c.decode(String.self, forKey: .senderId) : nil,
                kind: content.type ?? "",
                id: content.id ?? "",
                text: content.text,
                blocks: try c.decodeIfPresent([MdBlock].self, forKey: .blocks),
                quote: try c.decodeIfPresent(String.self, forKey: .quote),
                draft: try c.decodeIfPresent(String.self, forKey: .draft),
                links: try c.decodeIfPresent([String].self, forKey: .links)
            )
        case "dm_sent":
            let content = try c.decodeIfPresent(SentContent.self, forKey: .content)
            self = .dmSent(
                conversationId: try c.decode(String.self, forKey: .conversationId),
                id: try c.decode(String.self, forKey: .id),
                text: content?.text,
                createdAt: try c.decodeIfPresent(String.self, forKey: .createdAt),
                blocks: try c.decodeIfPresent([MdBlock].self, forKey: .blocks),
                replyTo: content?.replyTo,
                quote: try c.decodeIfPresent(String.self, forKey: .quote),
                draft: try c.decodeIfPresent(String.self, forKey: .draft),
                links: try c.decodeIfPresent([String].self, forKey: .links)
            )
        case "dm_waiting": self = .dmWaiting(conversationId: try c.decode(String.self, forKey: .conversationId), id: try c.decode(String.self, forKey: .id))
        case "dm_failed":
            self = .dmFailed(conversationId: try c.decode(String.self, forKey: .conversationId), id: try c.decode(String.self, forKey: .id), error: try c.decodeIfPresent(String.self, forKey: .error))
        case "dm_mode":
            self = .dmMode(conversationId: try c.decode(String.self, forKey: .conversationId), mode: try c.decode(String.self, forKey: .mode), reason: try c.decodeIfPresent(String.self, forKey: .reason))
        case "group_sent": self = .groupSent(conversationId: try c.decode(String.self, forKey: .conversationId), id: try c.decode(String.self, forKey: .id))
        case "group_plaintext":
            self = .groupPlaintext(conversationId: try c.decode(String.self, forKey: .conversationId), id: try c.decode(String.self, forKey: .id), blocked: try c.decode([Blocked].self, forKey: .blocked))
        case "mls_ready": self = .mlsReady(deviceId: try c.decodeIfPresent(String.self, forKey: .deviceId))
        case "mls_error": self = .mlsError(try c.decode(String.self, forKey: .message))
        case "mls_other_identity": self = .mlsOtherIdentity(registered: try c.decode(Bool.self, forKey: .registered))
        case "message_requests": self = .messageRequests(try c.decode([MessageRequest].self, forKey: .requests))
        case "report_form": self = .reportForm(try ReportForm(from: decoder))
        case "report_sent": self = .reportSent(error: try c.decodeIfPresent(String.self, forKey: .error))
        case "blocks": self = .blocks(try c.decode([Person].self, forKey: .blocked))
        case "friends":
            self = .friends(
                confirmed: try c.decode([Person].self, forKey: .confirmed),
                unconfirmed: try c.decode([Person].self, forKey: .unconfirmed),
                incoming: try c.decode([Person].self, forKey: .incoming),
                outgoing: try c.decode([Person].self, forKey: .outgoing)
            )
        case "reachable": self = .reachable(try c.decodeIfPresent([String].self, forKey: .ids) ?? [])
        case "sidebar":
            self = .sidebar(try c.decode([SidebarRow].self, forKey: .rows), hideMuted: try c.decode(Bool.self, forKey: .hideMuted))
        case "voice_granted": self = .voiceGranted
        case "voice_started": self = .voiceStarted(ok: try c.decode(Bool.self, forKey: .ok))
        case "voice_report": self = .voiceReport(speaking: try c.decode([String].self, forKey: .speaking), micSpeaking: try c.decode(Bool.self, forKey: .micSpeaking))
        case "voice_reconnecting": self = .voiceReconnecting
        case "voice_resumed": self = .voiceResumed
        case "voice_failed": self = .voiceFailed(try c.decode(String.self, forKey: .message))
        case "voice_dropped": self = .voiceDropped(try c.decodeIfPresent(String.self, forKey: .message))
        case "server_mute": self = .serverMute(muted: try c.decode(Bool.self, forKey: .muted), deafened: try c.decode(Bool.self, forKey: .deafened))
        case "call_incoming": self = .callIncoming(try Ring(from: decoder))
        case "call_ringing": self = .callRinging(try Ring(from: decoder))
        case "call_withdrawn":
            self = .callWithdrawn(
                conversationId: try c.decodeIfPresent(String.self, forKey: .conversationId),
                reason: try c.decodeIfPresent(String.self, forKey: .reason),
                message: try c.decodeIfPresent(String.self, forKey: .message)
            )
        case "call_error": self = .callError(try c.decodeIfPresent(String.self, forKey: .message))
        case "call_members": self = .callMembers(conversationId: try c.decode(String.self, forKey: .conversationId), people: try c.decodeIfPresent([CallSeat].self, forKey: .people) ?? [])
        case "profile": self = .profile(nickname: try c.decode(String.self, forKey: .nickname))
        case "picture_saved": self = .pictureSaved(error: try c.decodeIfPresent(String.self, forKey: .error))
        case "files_sent": self = .filesSent(conversationId: try c.decode(String.self, forKey: .conversationId), error: try c.decodeIfPresent(String.self, forKey: .error))
        case "theme":
            self = .theme(
                id: try c.decodeIfPresent(String.self, forKey: .id),
                dark: try c.decodeIfPresent([String: String].self, forKey: .dark) ?? [:],
                light: try c.decodeIfPresent([String: String].self, forKey: .light) ?? [:],
                chat: try c.decodeIfPresent(DmTheme.self, forKey: .chat),
                error: try c.decodeIfPresent(String.self, forKey: .error)
            )
        case "language": self = .language
        case "languages": self = .languages(try c.decode([LanguageOffer].self, forKey: .offers), settling: try c.decode(Bool.self, forKey: .settling))
        case "theme_presets": self = .themePresets(try c.decode([ThemeCollection].self, forKey: .collections), yours: try c.decodeIfPresent([ThemeCollection.Entry].self, forKey: .yours) ?? [])
        case "theme_read":
            self = .themeRead(
                name: try c.decodeIfPresent(String.self, forKey: .name),
                swatches: try c.decodeIfPresent([String?].self, forKey: .swatches) ?? [],
                error: try c.decodeIfPresent(String.self, forKey: .error)
            )
        case "user_volumes": self = .userVolumes(try c.decode([String: Int].self, forKey: .volumes))
        case "notify_prefs": self = .notifyPrefs(try NotifyPrefs(from: decoder))
        case "sound": self = .sound(try c.decode(String.self, forKey: .sound))
        case "threads": self = .threads(kind: try c.decode(String.self, forKey: .kind), try c.decode([ThreadSummary].self, forKey: .threads))
        case "thread_history":
            self = .threadHistory(thread: try c.decode(ThreadSummary.self, forKey: .thread), root: try c.decodeIfPresent(Message.self, forKey: .root), messages: try c.decode([Message].self, forKey: .messages),
                                  hasMore: try c.decode(Bool.self, forKey: .hasMore), older: try c.decode(Bool.self, forKey: .older))
        case "unread": self = .unread(try Unread(from: decoder))
        case "notify_menu": self = .notifyMenu(try NotifyMenu(from: decoder))
        case "scope": self = .scope(try ScopeView(from: decoder))
        case "thread_error": self = .threadError(try c.decode(String.self, forKey: .message))
        case "forum": self = .forum(try ForumView(from: decoder))
        case "readme": self = .readme(try ReadmeView(from: decoder))
        case "readme_editor", "readme_others", "readme_refused", "readme_saved", "readme_closed", "readme_note", "readme_mark": self = .readmeNews(try ReadmeNews(from: decoder))
        case "discord_dms": self = .discordDms(try c.decodeIfPresent([DiscordDm].self, forKey: .dms) ?? [], error: try c.decodeIfPresent(String.self, forKey: .error))
        case "discord_plan":
            self = .discordPlan(messages: try c.decodeIfPresent(Int.self, forKey: .messages) ?? 0, withFiles: try c.decodeIfPresent(Int.self, forKey: .withFiles) ?? 0, error: try c.decodeIfPresent(String.self, forKey: .error))
        case "discord_progress": self = .discordProgress(conversationId: try c.decode(String.self, forKey: .conversationId), try DiscordProgress(from: decoder))
        case "discord_done": self = .discordDone(conversationId: try c.decodeIfPresent(String.self, forKey: .conversationId), try DiscordDone(from: decoder))
        case "dm_imported": self = .dmImported(conversationId: try c.decode(String.self, forKey: .conversationId))
        case "file_opened": self = .fileOpened(id: try c.decode(String.self, forKey: .id), path: try c.decodeIfPresent(String.self, forKey: .path))
        case "file_link": self = .fileLink(url: try c.decode(String.self, forKey: .url), fresh: try c.decodeIfPresent(String.self, forKey: .fresh))
        case "member_card": self = .memberCard(try MemberCardArt(from: decoder))
        case "link_preview": self = .linkPreview(url: try c.decode(String.self, forKey: .url), card: try c.decodeIfPresent(LinkCard.self, forKey: .card))
        case "mic_level": self = .micLevel(db: try c.decode(Double.self, forKey: .db), speaking: try c.decode(Bool.self, forKey: .speaking))
        case "theme_editor": self = .themeEditor(try ThemeEditor(from: decoder), edited: false)
        case "theme_edited": self = .themeEditor(try c.decode(ThemeEditor.self, forKey: .editor), edited: true)
        case "theme_saved": self = .themeSaved(id: try c.decodeIfPresent(String.self, forKey: .id), error: try c.decodeIfPresent(String.self, forKey: .error))
        case "account":
            self = .account(
                signedIn: try c.decode(Bool.self, forKey: .signedIn),
                email: try c.decodeIfPresent(String.self, forKey: .email),
                error: try c.decodeIfPresent(String.self, forKey: .error),
                needsApproval: try c.decodeIfPresent(Bool.self, forKey: .needsApproval) ?? false
            )
        case "push_left": self = .pushLeft
        case "account_sign_in": self = .accountSignIn(url: try c.decode(URL.self, forKey: .url))
        case "dm_themes": self = .dmThemes(try c.decode([DmThemeSection].self, forKey: .sections), prompt: try c.decode(String.self, forKey: .prompt))
        case "theme_made": self = .themeMade(try c.decodeIfPresent(DmTheme.self, forKey: .theme), leads: try c.decodeIfPresent([[String]].self, forKey: .leads) ?? [], error: try c.decodeIfPresent(String.self, forKey: .error))
        case "theme_turned": self = .themeTurned(path: try c.decode(String.self, forKey: .path), ok: try c.decode(Bool.self, forKey: .ok))
        case "theme_worn": self = .themeWorn(error: try c.decodeIfPresent(String.self, forKey: .error))
        case "dm_art":
            self = .dmArt(key: try c.decode(String.self, forKey: .key), width: try c.decode(Int.self, forKey: .width), height: try c.decode(Int.self, forKey: .height),
                          png: try c.decodeIfPresent(Data.self, forKey: .png), path: try c.decodeIfPresent(String.self, forKey: .path))
        case "art":
            self = .art(
                kind: try c.decode(String.self, forKey: .kind),
                key: try c.decode(String.self, forKey: .key),
                png: try c.decodeIfPresent(String.self, forKey: .png).flatMap { Data(base64Encoded: $0) }
            )
        case "seed_words": self = .seedWords(try c.decode(String.self, forKey: .words))
        case "scanned": self = .scanned(want: try c.decode(String.self, forKey: .want), ok: try c.decode(Bool.self, forKey: .ok), text: try c.decodeIfPresent(String.self, forKey: .text))
        case "backup_unreachable": self = .backupUnreachable
        case "seed_restored": self = .seedRestored(ok: try c.decode(Bool.self, forKey: .ok), message: try c.decodeIfPresent(String.self, forKey: .message))
        case "dm_devices": self = .dmDevices(try c.decodeIfPresent([OwnDevice].self, forKey: .devices), message: try c.decodeIfPresent(String.self, forKey: .message))
        case "dm_device_removed": self = .dmDeviceRemoved(deviceId: try c.decode(String.self, forKey: .deviceId), message: try c.decodeIfPresent(String.self, forKey: .message))
        case "dm_devices_changed": self = .dmDevicesChanged
        case "dm_notice":
            self = .dmNotice(conversationId: try c.decode(String.self, forKey: .conversationId), peer: try c.decode(String.self, forKey: .peer), text: try c.decodeIfPresent(String.self, forKey: .text), actions: try c.decode([NoticeAction].self, forKey: .actions))
        case "dm_codes": self = .dmCodes(try DmCodes(from: decoder))
        case "dm_told": self = .dmTold(try c.decode(String.self, forKey: .text))
        case "approve_ask": self = .approveAsk(try ApproveAsk(from: decoder))
        case "link": self = .link(try Pairing(from: decoder))
        case "link_committing": self = .linkCommitting
        case "link_steps": self = .linkSteps(try c.decode([LinkStep].self, forKey: .rows))
        case "link_commit": self = .linkCommit(servers: try c.decode([PairedServer].self, forKey: .servers))
        case "link_history": self = .linkHistory
        case "approve": self = .approve(try Pairing(from: decoder))
        case "rights": self = .rights(try Rights(from: decoder))
        case "storage_overview": self = .settingsPage(try c.decode(SettingsForm.self, forKey: .page), toast: nil)
        case "settings_page", "roles":
            let toast = try c.decodeIfPresent(String.self, forKey: .toast)
            let done = try c.decodeIfPresent(String.self, forKey: .done)
            let open = try c.decodeIfPresent(String.self, forKey: .open)
            self = .settingsPage(try c.decode(SettingsForm.self, forKey: .page), toast: toast, done: done, open: open)
        case "server_settings": self = .serverSettings(try ServerOverview(from: decoder))
        case "invites": self = .invites(try InviteList(from: decoder))
        case "bans": self = .bans(loaded: try c.decode(Bool.self, forKey: .loaded), bans: try c.decode([Ban].self, forKey: .bans))
        case "member_actions":
            self = .memberActions(id: try c.decode(String.self, forKey: .id), items: try c.decode([MemberAction].self, forKey: .items), report: try c.decode(Bool.self, forKey: .report))
        case "moderation_done": self = .moderationDone(try c.decode(String.self, forKey: .message))
        case "report_user": self = .reportUser(id: try c.decode(String.self, forKey: .id), message: try c.decode(String.self, forKey: .message))
        case "member_roles":
            self = .memberRoles(roles: try c.decode([ServerRole].self, forKey: .roles), held: try c.decode([HeldRoles].self, forKey: .held), mine: try c.decode(String.self, forKey: .mine))
        case "push_preview": self = .pushPreview(try PushOpened(from: decoder))
        default: throw DecodingError.dataCorruptedError(forKey: .type, in: c, debugDescription: "unknown event \(type)")
        }
    }
}

public struct PushOpened: Decodable, Sendable, Equatable {
    public struct Preview: Decodable, Sendable, Equatable {
        public let t: String
        public let s: String?
        public let b: String
    }

    public struct Open: Decodable, Sendable, Equatable {
        public let to: String
        public let id: String?
        public let at: String?
    }

    public let host: String?
    public let preview: Preview?
    public let open: Open?
}

public enum GrytError: Error {
    case badConfig
    case stopped
}

public final class GrytSession: @unchecked Sendable {
    public let events: AsyncStream<Event>
    private let continuation: AsyncStream<Event>.Continuation
    // One line for every session, so what one is told comes before what the next is, and none of it holds up a frame.
    private static let line = DispatchQueue(label: "chat.gryt.commands", qos: .userInitiated)
    private let lock = NSLock()
    private var handle: OpaquePointer?
    private let sink: Unmanaged<EventSink>
    private var video: Unmanaged<VideoSink>?
    private let storage: DeviceStorage?

    public init(config: [String: String] = [:], storage: DeviceStorage? = nil) throws {
        let json = String(decoding: try JSONEncoder().encode(config), as: UTF8.self)
        let made = if let storage {
            withUnsafePointer(to: DeviceStorage.callbacks(storage)) { gryt_session_new(json, $0) }
        } else {
            gryt_session_new(json, nil)
        }
        guard let handle = made else { throw GrytError.badConfig }
        self.handle = handle
        self.storage = storage
        (events, continuation) = AsyncStream.makeStream(of: Event.self)
        sink = Unmanaged.passRetained(EventSink(continuation))
        gryt_session_set_event_callback(handle, { data, json in
            Unmanaged<EventSink>.fromOpaque(data!).takeUnretainedValue().yield(String(cString: json!))
        }, sink.toOpaque())
    }

    deinit {
        stop()
        nonisolated(unsafe) let (sink, video) = (sink, video)
        Self.line.async { sink.release(); video?.release() }
    }

    public typealias VideoHandler = @Sendable (_ user: String, _ track: UInt8, _ codec: UInt8, _ data: UnsafeBufferPointer<UInt8>) -> Void

    // Called off the main thread with frames of what was asked for with videoWatch; data lives for the call.
    public func onVideo(_ handler: @escaping VideoHandler) {
        lock.lock()
        defer { lock.unlock() }
        guard let handle else { return }
        let box = Unmanaged.passRetained(VideoSink(handler))
        gryt_session_set_video_callback(handle, { data, user, track, codec, _, bytes, len in
            Unmanaged<VideoSink>.fromOpaque(data!).takeUnretainedValue().handler(String(cString: user!), track, codec, UnsafeBufferPointer(start: bytes, count: len))
        }, box.toOpaque())
        video?.release()
        video = box
    }

    // Your own video, encoded as H.264 in Annex B; nil outside a call, true when the next frame should be a keyframe.
    public func sendVideo(track: UInt8, keyframe: Bool, data: UnsafeRawBufferPointer) -> Bool? {
        lock.lock()
        defer { lock.unlock() }
        guard let handle, let bytes = data.bindMemory(to: UInt8.self).baseAddress else { return nil }
        let r = gryt_session_send_video(handle, track, keyframe ? 1 : 0, bytes, data.count)
        return r < 0 ? nil : r == 1
    }

    public func send(_ command: Command) throws {
        let json = String(decoding: try JSONEncoder().encode(command), as: UTF8.self)
        lock.lock()
        defer { lock.unlock() }
        guard let handle else { throw GrytError.stopped }
        nonisolated(unsafe) let to = handle
        Self.line.async { gryt_session_send_json(to, json) }
    }

    public static func openPush(tag: String, blob: String, storage: DeviceStorage = .app) -> PushOpened? {
        guard let command = try? JSONEncoder().encode(Command.pushOpen(tag: tag, blob: blob)),
              let handle = withUnsafePointer(to: DeviceStorage.callbacks(storage), { gryt_session_new("{}", $0) }) else { return nil }
        defer { gryt_session_free(handle) }
        guard gryt_session_send_json(handle, String(decoding: command, as: UTF8.self)) == 0, let json = gryt_session_poll_event_json(handle) else { return nil }
        defer { gryt_string_free(json) }
        guard case let .pushPreview(opened) = try? JSONDecoder().decode(Event.self, from: Data(String(cString: json).utf8)) else { return nil }
        return opened
    }

    // Resumes once every session stopped before this is really gone.
    public static func settled() async {
        await withCheckedContinuation { then in line.async { then.resume() } }
    }

    public func stop() {
        lock.lock()
        nonisolated(unsafe) let handle = self.handle
        self.handle = nil
        if let handle { Self.line.async { gryt_session_free(handle) } }
        lock.unlock()
        continuation.finish()
    }
}

private final class VideoSink {
    let handler: GrytSession.VideoHandler
    init(_ handler: @escaping GrytSession.VideoHandler) { self.handler = handler }
}

private final class EventSink: @unchecked Sendable {
    private let continuation: AsyncStream<Event>.Continuation
    private let decoder = JSONDecoder()

    init(_ continuation: AsyncStream<Event>.Continuation) {
        self.continuation = continuation
        decoder.keyDecodingStrategy = .convertFromSnakeCase
    }

    func yield(_ json: String) {
        continuation.yield((try? decoder.decode(Event.self, from: Data(json.utf8))) ?? .unknown(json))
    }
}

public struct NotifyMenu: Decodable, Equatable, Sendable, Identifiable {
    public struct Choice: Decodable, Equatable, Sendable { public let label: String; public let level: String? }
    public let host: String
    public let conversationId: String
    public let message: String
    public let choices: [Choice]
    public var id: String { conversationId }
}

public struct ScopeView: Decodable, Equatable, Sendable {
    public struct Option: Decodable, Equatable, Sendable { public let value: String; public let label: String; public let hint: String; public let selected: Bool }
    public struct Role: Decodable, Equatable, Sendable { public let id: String; public let name: String; public let selected: Bool }
    public struct Row: Decodable, Equatable, Sendable { public let permission: String; public let label: String; public let state: String; public let inherited: Bool }
    public let channelId: String?
    public let loading: Bool
    public let saving: Bool
    public let unchanged: Bool
    public let folderNote: String?
    public let canFollow: Bool
    public let options: [Option]
    public let line: String
    public let custom: Bool
    public let roles: [Role]
    public let rows: [Row]
}

// The notification centre as it's drawn: grouped, worded and dated. Kept on this phone.
public struct Inbox: Decodable, Equatable, Sendable {
    public struct Requests: Decodable, Equatable, Sendable {
        public struct Person: Decodable, Equatable, Sendable {
            public let host: String
            public let id: String
        }
        public let kind: String
        public let title: String
        public let line: String
        public let people: [Person]
        public let unread: Bool
    }

    public struct Group: Decodable, Equatable, Sendable, Identifiable {
        public let title: String
        public let rows: [InboxItem]
        // How many to show before asking.
        public let short: Int?
        public var id: String { title }
    }

    public let unseen: Int
    public let requests: Requests?
    public var messageRequests: Requests? = nil
    public let groups: [Group]

    public init() { (unseen, requests, groups) = (0, nil, []) }
}

public struct InboxItem: Decodable, Equatable, Sendable, Identifiable {
    public struct Part: Decodable, Equatable, Sendable {
        public let text: String
        public let bold: Bool
    }

    public let id: String
    public let kind: String
    public let badge: String
    public let emoji: String?
    public let host: String
    public let conversationId: String?
    public let messageId: String
    public let threadId: String?
    public let people: [String]
    public let parts: [Part]
    public let age: String
    public let picture: MessageFile?
    public let read: Bool
}

// The match sits between U+0002 and U+0003.
public struct DmHit: Decodable, Equatable, Sendable, Identifiable {
    public let conversationId: String
    public let messageId: String
    public let senderId: String
    public let text: String
    public let createdAt: String
    public var id: String { "\(conversationId)/\(messageId)" }
}

public struct Unread: Decodable, Equatable, Sendable {
    public var unread: [String: Int] = [:]
    public var mentions: [String: Int] = [:]
    public var threads: [String: Int] = [:]
    public var threadUnread: [String: Int] = [:]
    public var threadMentions: [String: Int] = [:]
    public init() {}
    public var waiting: Int { [unread, mentions, threadUnread].reduce(0) { $0 + $1.values.reduce(0, +) } }
}
