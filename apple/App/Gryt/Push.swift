import Gryt
import UIKit
import UserNotifications

final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    let accounts = Accounts()

    func application(_ application: UIApplication, didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        return true
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        accounts.shell?.pushToken = deviceToken.map { String(format: "%02x", $0) }.joined()
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification, withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        completionHandler(.list)
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler completionHandler: @escaping () -> Void) {
        let info = response.notification.request.content.userInfo
        let opened = (info["c"] as? String).flatMap { GrytSession.openPush(tag: $0, blob: info["p"] as? String ?? "") }
        completionHandler()
        if let opened { Task { @MainActor in self.accounts.shell?.openPushed(opened) } }
    }
}

extension Shell {
    var pushChoices: [String: Bool] {
        get { UserDefaults.account.dictionary(forKey: "gryt.pushChoice") as? [String: Bool] ?? [:] }
        set { UserDefaults.account.set(newValue, forKey: "gryt.pushChoice") }
    }

    // Only about the server on screen, and never over linking a device, which a prompt would stop.
    var pushAsking: JoinedServer? {
        guard welcomeSeen, tab == .server, !linking, let server, pushAsks.contains(server.host) else { return nil }
        return server
    }

    func pushReady(_ connection: ServerConnection) {
        let host = connection.server.host
        switch pushChoices[host] {
        case true?: if let pushToken { connection.registerPush(pushToken) } else { askForPushToken() }
        case false?: break
        case nil: if foreground, !pushAsks.contains(host) { pushAsks.append(host) }
        }
    }

    func answerPush(_ host: String, _ yes: Bool) {
        pushAsks.removeAll { $0 == host }
        pushChoices[host] = yes
        guard let connection = connections[host] else { return }
        if yes { pushReady(connection) } else { connection.unregisterPush() }
    }

    func setNotify(_ command: Command) {
        try? you?.send(command)
        for (host, connection) in connections {
            if connection.status == .ready { connection.ask(.unread) }
            if pushChoices[host] == true { pushReady(connection) }
        }
    }

    private func askForPushToken() {
        if let dev = ProcessInfo.processInfo.environment["GRYT_DEV_PUSH_TOKEN"] {
            UNUserNotificationCenter.current().requestAuthorization(options: [.provisional]) { _, _ in }
            return pushToken = dev
        }
        Task {
            guard (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) == true else { return }
            UIApplication.shared.registerForRemoteNotifications()
        }
    }

    func registerPush(_ token: String) {
        let on = pushChoices
        for (host, connection) in connections where on[host] == true { connection.registerPush(token) }
    }

    func openPushed(_ opened: PushOpened) {
        guard let host = opened.host, servers.contains(where: { $0.host == host }) else { return }
        activeHost = host
        if let id = opened.open?.id, let message = opened.open?.at { jumpTo = Spot(conversation: id, message: message) }
        switch (opened.open?.to, opened.open?.id) {
        case ("friends", _): (tab, requestsOpen) = (.notices, true)
        case ("you", _): tab = .you
        case let ("conversation", id?): (openDm, tab) = (DmTarget(host: host, id: id), .messages)
        case let ("channel", id?): (openChannels[host], tab) = (id, .server)
        default: tab = .server
        }
    }
}
