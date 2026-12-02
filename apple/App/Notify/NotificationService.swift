import Gryt
import UserNotifications

final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(_ request: UNNotificationRequest, withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent,
              let tag = content.userInfo["c"] as? String, let blob = content.userInfo["p"] as? String,
              let preview = GrytSession.openPush(tag: tag, blob: blob)?.preview else { return contentHandler(request.content) }
        content.title = preview.t
        content.subtitle = preview.s ?? ""
        content.body = preview.b
        contentHandler(content)
    }
}
