import os
import TroupeShared
import UIKit

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {}

/// Opens the one window and tells the app what iOS says. Every screen in it is Compose.
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options connectionOptions: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        #if DEBUG
        let window = TouchLogWindow(windowScene: scene)
        #else
        let window = UIWindow(windowScene: scene)
        #endif
        window.backgroundColor = UIColor(named: "LaunchBackground")
        window.rootViewController = PhoneApp.shared.window()
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-tour") { window.rootViewController = MainViewControllerKt.MainViewController() }
        #endif
        window.makeKeyAndVisible()
        self.window = window
        open(connectionOptions.urlContexts)
        connectionOptions.userActivities.forEach(follow)
    }

    func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
        open(URLContexts)
    }

    func scene(_ scene: UIScene, continue userActivity: NSUserActivity) {
        follow(userActivity)
    }

    func sceneWillEnterForeground(_ scene: UIScene) {
        PhoneApp.shared.shown()
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        PhoneApp.shared.active()
    }

    func sceneDidEnterBackground(_ scene: UIScene) {
        PhoneApp.shared.hidden()
    }

    private func open(_ links: Set<UIOpenURLContext>) {
        links.forEach { PhoneApp.shared.open(url: $0.url.absoluteString) }
    }

    private func follow(_ activity: NSUserActivity) {
        guard activity.activityType == NSUserActivityTypeBrowsingWeb, let url = activity.webpageURL else { return }
        PhoneApp.shared.open(url: url.absoluteString)
    }
}

#if DEBUG
/// Writes the touches that reach the app to the log of the phone. When a tap of the walk does nothing, this
/// tells a touch that never came from one that the page did not take.
private final class TouchLogWindow: UIWindow {
    private let log = Logger(subsystem: "dev.usetroupe.ios", category: "touches")

    override func sendEvent(_ event: UIEvent) {
        for touch in event.allTouches ?? [] where touch.phase == .began || touch.phase == .ended || touch.phase == .cancelled {
            let what = touch.phase == .began ? "down" : touch.phase == .ended ? "up" : "cancelled"
            let place = touch.location(in: self)
            let active = windowScene?.activationState == .foregroundActive
            log.notice("\(what, privacy: .public) at \(Int(place.x)),\(Int(place.y)), the app is \(active ? "active" : "not active", privacy: .public)")
        }
        super.sendEvent(event)
    }
}
#endif
