import Gryt
import QuartzCore
import SwiftUI

enum TourKind { case first, owner }

extension Shell {
    func showTour() {
        (tourAsks, touring) = (false, .first)
    }

    func finishTour() {
        if touring == .owner {
            connection?.ownerTourSeen = true
            connection?.ask(.ownerTourSeen)
        } else { tourSeen = true }
        touring = nil
    }

    fileprivate func enter(_ step: String?) {
        switch step {
        case "tab:you": settingsOpen = false; tab = .you
        case "tab:server": settingsOpen = false; tab = .server
        case "server-settings": openSettings()
        default: break
        }
    }
}

@MainActor enum TourTargets {
    static var rects: [String: CGRect] = [:]
}

extension View {
    func tourTarget(_ id: String?) -> some View { modifier(TourTarget(id: id)) }
}

// A page that comes back with the same frame reports no change, so the last frame is put back on appear.
private struct TourTarget: ViewModifier {
    let id: String?
    @State private var rect: CGRect?

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { r in
                rect = r
                if let id { TourTargets.rects[id] = r }
            }
            .onAppear { if let id, let rect { TourTargets.rects[id] = rect } }
            .onDisappear { if let id { TourTargets.rects[id] = nil } }
    }
}

private struct Line: Equatable {
    let id: String
    let title: String
    var body: String?
}

private func pause(_ ms: Int) async -> Bool { (try? await Task.sleep(for: .milliseconds(ms))) != nil }

struct TourOverlay: View {
    let kind: TourKind
    @Environment(Shell.self) private var shell
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var frame = CGRect.zero
    @State private var later = false
    @State private var index = 0
    @State private var rect: CGRect?
    @State private var waving = true
    @State private var focusing = false
    @State private var arrived = false
    @State private var bye = false
    @State private var gone = false

    fileprivate static let script = Tour.script()

    var body: some View {
        if let script = Self.script {
            content(script, kind == .owner ? script.ownerSteps : script.steps)
        }
    }

    private func content(_ script: TourScript, _ steps: [TourStep]) -> some View {
        let step = steps[index]
        let lit = arrived && !bye ? rect : nil
        let asking = shell.tourAsks && waving && !bye
        let hello = Line(id: "hello", title: kind == .owner ? script.ownerHello : shell.tourAsks ? script.firstAsk : script.hello)
        let byeLine = Line(id: "bye", title: later ? (kind == .owner ? script.ownerLater : script.firstLater) : kind == .owner ? script.ownerBye : script.bye)
        var said: Line? = waving ? hello : nil
        if lit != nil { said = Line(id: step.id, title: step.title, body: step.body) }
        if bye { said = byeLine }
        let cut = lit?.insetBy(dx: -script.halo, dy: -script.halo)
        return ZStack(alignment: .topLeading) {
            Color.clear.contentShape(Rectangle())
            Group {
                Path { p in
                    p.addRect(CGRect(origin: .zero, size: frame.size))
                    if let cut { p.addRoundedRect(in: cut, cornerSize: CGSize(width: Theme.radiusMd, height: Theme.radiusMd)) }
                }
                .fill(Color.black.opacity(0.55), style: FillStyle(eoFill: true))
                .allowsHitTesting(false)
                if let cut {
                    RoundedRectangle(cornerRadius: Theme.radiusMd).stroke(Theme.accent, lineWidth: 2)
                        .frame(width: cut.width, height: cut.height).offset(x: cut.minX, y: cut.minY).allowsHitTesting(false)
                }
                GuideOwl(
                    target: rect, line: said, mood: waving || bye ? "happy" : step.mood, waving: (waving || bye) && !still,
                    point: step.point, focusing: focusing && !bye, gone: gone, size: frame.size,
                    controls: asking ? AnyView(answers(script)) : lit == nil ? nil : AnyView(controls(steps.count, last: index == steps.count - 1, title: step.title))
                )
            }
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame = $0 }
        .ignoresSafeArea()
        .allowsHitTesting(!bye)
        .task { if !shell.tourAsks, await pause(still ? 0 : script.helloMs) { waving = false } }
        .task(id: waving ? -1 : index) {
            guard !waving else { return }
            rect = nil
            arrived = false
            let force = step.enter != nil && !still
            focusing = force
            defer { focusing = false }
            if force { guard await pause(script.forceMs) else { return } }
            shell.enter(step.enter)
            let entered = Date.now
            guard await pause(still ? 0 : script.settleMs) else { return }
            focusing = false
            while !bye {
                if let found = measure(step.target) {
                    if rect != found { rect = found }
                } else if Date.now.timeIntervalSince(entered) * 1000 > Double(script.targetWaitMs) {
                    next(steps.count)
                    return
                }
                guard await pause(script.pollMs) else { return }
            }
        }
        .task(id: rect != nil) { if rect != nil, await pause(still ? 0 : script.flyMs) { arrived = true } }
        .task(id: bye) {
            guard bye, await pause(still ? 1500 : script.byeMs) else { return }
            gone = true
            if await pause(450) { shell.finishTour() }
        }
    }

    private func answers(_ script: TourScript) -> some View {
        HStack(spacing: 8) {
            GrytButton(title: script.notNow, tone: .neutral, size: .small) { (later, bye) = (true, true) }
            GrytButton(title: script.show, size: .small) { waving = false }
        }
        .accessibilityElement(children: .contain)
    }

    private func controls(_ count: Int, last: Bool, title: String) -> some View {
        HStack(spacing: 8) {
            Text("\(index + 1)/\(count)").font(Theme.font(12)).monospacedDigit().foregroundStyle(Theme.muted)
            GrytButton(title: tr("Skip"), tone: .ghost, size: .small) { bye = true }
            if index > 0 { GrytButton(title: tr("Back"), tone: .neutral, size: .small) { index -= 1 } }
            GrytButton(title: last ? tr("Done") : tr("Next"), size: .small) { next(count) }
        }
        .padding(.vertical, 4).padding(.leading, 12).padding(.trailing, 4)
        .background(Theme.surfaceRaised, in: Capsule())
        .accessibilityElement(children: .contain)
        .accessibilityLabel(title)
    }

    private func next(_ count: Int) {
        if index == count - 1 { bye = true } else { index += 1 }
    }

    // A target scrolled or paged off screen counts as missing.
    private func measure(_ id: String) -> CGRect? {
        guard let r = TourTargets.rects[id]?.offsetBy(dx: -frame.minX, dy: -frame.minY) else { return nil }
        return CGRect(origin: .zero, size: frame.size).contains(CGPoint(x: r.midX, y: r.midY)) ? r : nil
    }
}

private enum Ease {
    static func inOut(_ t: Double) -> Double { t < 0.5 ? 4 * t * t * t : 1 - pow(-2 * t + 2, 3) / 2 }
    static func out(_ t: Double) -> Double { 1 - pow(1 - t, 4) }
    static func `in`(_ t: Double) -> Double { t * t * t }
    static func spring(_ t: Double) -> Double { t >= 1 ? 1 : 1 - exp(-6.5 * t) * cos(8.5 * t) }
}

private final class OwlMotion {
    struct Tween { let from, to, start, dur: Double; let e: (Double) -> Double }
    var values: [String: Double] = ["scale": 0, "rise": -1, "paws": 0, "arm": 0, "pop": 0, "o": 0, "aura": 0]
    var tweens: [String: Tween] = [:]
    var pos: CGPoint?
    var vel = CGVector.zero
    var look = CGPoint.zero
    var lean = 0.0
    var last = CACurrentMediaTime() * 1000
    var settled = 1.0
    var looks = [CGPoint.zero]
    var wanderFrom = 0.0
    var wanderUntil = 0.0
    var wanderNext = CACurrentMediaTime() * 1000 + 6000
    var talkUntil = 0.0
    var aim = 0.0
    var lastTarget: CGRect?

    func get(_ key: String, _ now: Double) -> Double {
        guard let tw = tweens[key] else { return values[key] ?? 0 }
        let p = min(1, max(0, (now - tw.start) / tw.dur))
        if p >= 1 {
            values[key] = tw.to
            tweens[key] = nil
        }
        return tw.from + (tw.to - tw.from) * tw.e(p)
    }

    func to(_ key: String, _ v: Double, _ dur: Double, _ e: @escaping (Double) -> Double, _ still: Bool) {
        let now = CACurrentMediaTime() * 1000
        if still {
            tweens[key] = nil
            values[key] = v
            return
        }
        tweens[key] = Tween(from: get(key, now), to: v, start: now, dur: dur, e: e)
    }

    static func spot() -> CGPoint {
        let angle = Double.random(in: 0..<(2 * .pi)), reach = 0.5 + Double.random(in: 0..<0.5)
        return CGPoint(x: cos(angle) * reach, y: sin(angle) * reach)
    }

    // Critically damped spring toward home; the eyes follow the target, or the flight, or a wander now and then.
    func tick(_ now: Double, home: CGPoint, target: CGRect?, waving: Bool, still: Bool) -> CGPoint {
        var p = pos ?? home
        let dt = min(0.25, (now - last) / 1000)
        last = now
        if still {
            p = home
            vel = .zero
        } else {
            let k = 5.0, c = 2 * sqrt(k)
            var left = dt
            while left > 0 {
                let step = min(1.0 / 60, left)
                let ax = k * (home.x - p.x) - c * vel.dx, ay = k * (home.y - p.y) - c * vel.dy
                vel.dx += ax * step
                vel.dy += ay * step
                p.x += vel.dx * step
                p.y += vel.dy * step
                lean += (max(-18, min(18, vel.dx * 0.012 + ax * 0.004)) - lean) * min(1, step * 10)
                left -= 1.0 / 60
            }
        }
        pos = p
        var want = CGPoint.zero
        if let t = target {
            let dx = t.midX - p.x, dy = t.midY - p.y, d = max(hypot(dx, dy), 1), m = min(1, d / 300)
            want = CGPoint(x: dx / d * m, y: dy / d * m)
        }
        if now > wanderNext {
            looks = [Self.spot(), Self.spot(), Self.spot()]
            wanderFrom = now
            wanderUntil = now + 5000 + Double.random(in: 0..<1500)
            wanderNext = wanderUntil + 5000 + Double.random(in: 0..<4000)
        }
        if !still && now < wanderUntil { want = looks[min(looks.count - 1, Int((now - wanderFrom) / 2200))] }
        if waving { want = CGPoint(x: 0.98, y: -0.2) }
        let speed = hypot(vel.dx, vel.dy), m = min(1, speed / 300)
        let go = CGPoint(x: vel.dx / max(speed, 1e-9), y: vel.dy / max(speed, 1e-9))
        settled = still ? 1 : settled + ((speed < 25 ? 1 : 0) - settled) * (1 - exp(-8 * dt))
        let follow = 1 - exp(-2.2 * dt)
        look.x += (want.x * (1 - m) + (speed > 0 ? go.x : 0) * m - look.x) * follow
        look.y += (want.y * (1 - m) + (speed > 0 ? go.y : 0) * m - look.y) * follow
        if let t = target { aim = atan2(t.midY - p.y, t.midX - p.x) * 180 / .pi }
        return p
    }
}

private struct GuideOwl: View {
    let target: CGRect?
    let line: Line?
    let mood: String
    let waving: Bool
    let point: Bool
    let focusing: Bool
    let gone: Bool
    let size: CGSize
    let controls: AnyView?
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var m = OwlMotion()
    @State private var said: Line?
    @State private var face = "open"
    @State private var columnHeight = 140.0

    private static let paths = (TourOverlay.script?.owl ?? [:]).mapValues(Path.init(segments:))
    private static let disc = paths["disc"] ?? Path()
    private static let owlSize = TourOverlay.script?.size ?? 80
    private static let viewbox = TourOverlay.script?.viewbox ?? 1269

    var body: some View {
        TimelineView(.animation) { _ in
            let now = CACurrentMediaTime() * 1000
            let _ = { if let target { m.lastTarget = target } }()
            let place = Tour.place(target: m.lastTarget, size: size, columnHeight: columnHeight)
            let home = place.map { CGPoint(x: $0.x, y: $0.y) } ?? CGPoint(x: size.width / 2, y: size.height / 2)
            let pos = m.tick(now, home: home, target: target, waving: waving, still: still)
            let s = Self.owlSize
            let scale = m.get("scale", now), aura = m.get("aura", now), pop = m.get("pop", now)
            ZStack(alignment: .topLeading) {
                if aura > 0.01 {
                    ZStack { ForEach([1, 0.9, 0.8, 0.7, 0.6], id: \.self) { r in Circle().fill(Theme.accent.opacity(0.1)).frame(width: s * 2 * r, height: s * 2 * r) } }
                        .frame(width: s * 2, height: s * 2)
                        .scaleEffect((0.85 + 0.08 * sin(now / 420)) * scale)
                        .opacity(aura * 0.9)
                        .offset(x: pos.x - s, y: pos.y - s)
                }
                owl(now, place: place, pos: pos)
                    .frame(width: s * 2, height: s * 2)
                    .rotationEffect(.degrees(m.lean))
                    .scaleEffect(scale)
                    .offset(x: pos.x - s, y: pos.y - s)
                    .accessibilityHidden(true)
                if let place { column(place, pos: pos, pop: pop) }
            }
            .opacity(m.get("o", now))
        }
        .allowsHitTesting(true)
        .task {
            m.to("o", 1, 300, Ease.out, false)
            m.to("scale", 1, 700, Ease.spring, still)
            guard await pause(still ? 0 : 250) else { return }
            m.to("rise", -0.55, 600, Ease.out, still)
            guard await pause(still ? 0 : 600) else { return }
            m.to("rise", 0, 420, Ease.spring, still)
            m.to("paws", 1, 420, Ease.out, still)
        }
        .task(id: line?.id) { await talk() }
        .onChange(of: gone) {
            guard gone else { return }
            m.to("scale", 0, 400, Ease.in, still)
            m.to("o", 0, 400, Ease.in, false)
            m.to("pop", 0, 280, Ease.in, still)
        }
        .onChange(of: focusing) {
            if focusing { m.to("arm", 0, 300, Ease.inOut, still) }
            m.to("rise", focusing ? 0.35 : 0, 500, Ease.inOut, still)
            m.to("aura", focusing ? 1 : 0, focusing ? 500 : 400, Ease.inOut, still)
        }
        .onChange(of: waving) { if !waving { tuck() } }
    }

    private func tuck() {
        m.to("arm", 0, 380, Ease.inOut, still)
        m.to("rise", 0, 420, Ease.inOut, still)
    }

    // Words at 260ms each, then the mood shows; a wink opens again after 700ms.
    private func talk() async {
        guard let line else {
            m.to("pop", 0, 280, Ease.in, still)
            if !waving { tuck() }
            return
        }
        said = line
        face = "open"
        let text = "\(line.title) \(line.body ?? "")"
        let talking = text.split(whereSeparator: \.isWhitespace).count * 260
        m.talkUntil = CACurrentMediaTime() * 1000 + Double(talking)
        m.to("pop", 0, 1, Ease.out, true)
        m.to("pop", 1, 520, Ease.spring, still)
        if point || waving {
            m.to("rise", 1, 450, Ease.out, still)
            m.to("arm", 1, 520, Ease.spring, still)
        } else {
            tuck()
        }
        let mood = mood
        var events: [(Int, () -> Void)] = [(talking, { face = mood })]
        if mood == "wink" { events.append((talking + 700, { face = "open" })) }
        if !waving { events.append((700 + (line.title.count + (line.body?.count ?? 0)) * 38, tuck)) }
        var at = 0
        for (t, run) in events.sorted(by: { $0.0 < $1.0 }) {
            guard await pause(t - at) else { return }
            at = t
            run()
        }
    }

    private func owl(_ now: Double, place: TourPlace?, pos: CGPoint) -> some View {
        var pose = OwlPose()
        pose.lookX = m.look.x
        pose.lookY = m.look.y
        pose.rise = m.get("rise", now)
        pose.arm = m.get("arm", now) * m.settled
        pose.aim = waving ? -40 + 22 * sin(now / 140) : m.aim
        pose.left = !waving && target.map { $0.midX < (place?.x ?? pos.x) - 40 } == true
        pose.shift = max(-1, min(1, m.vel.dx / 500))
        pose.paws = m.get("paws", now)
        pose.mood = focusing ? "focus" : face
        pose.now = now
        pose.talking = now < m.talkUntil
        pose.still = still
        let shapes = Tour.owl(pose)
        let s = Self.owlSize, k = s / Self.viewbox
        return Canvas { ctx, _ in
            for shape in shapes {
                let p: Path
                switch shape.path {
                case .named(let name): p = Self.paths[name] ?? Path()
                case .inline(let segments): p = Path(segments: segments)
                }
                var c = ctx
                c.translateBy(x: s / 2, y: s / 2)
                c.scaleBy(x: k, y: k)
                if shape.clip { c.clip(to: Self.disc) }
                let t = shape.t
                c.concatenate(CGAffineTransform(a: t[0], b: t[1], c: t[2], d: t[3], tx: t[4], ty: t[5]))
                c.opacity = shape.opacity
                if let fill = shape.fill.flatMap(UIColor.init(hex:)) {
                    c.fill(p, with: .color(Color(uiColor: fill)))
                } else if let stroke = shape.stroke.flatMap(UIColor.init(hex:)) {
                    c.stroke(p, with: .color(Color(uiColor: stroke)), style: StrokeStyle(lineWidth: shape.width ?? 1, lineCap: .round))
                }
            }
        }
    }

    private func column(_ place: TourPlace, pos: CGPoint, pop: Double) -> some View {
        let gap = 12.0, half = Self.owlSize / 2
        let top = place.above ? pos.y - half - gap - columnHeight : pos.y + half + gap
        return VStack(alignment: .leading, spacing: 8) {
            if let said, pop > 0.01 {
                VStack(alignment: .leading, spacing: 4) {
                    Text(said.title).font(Theme.font(17, 700)).lineSpacing(2)
                    if let body = said.body { Text(body).font(Theme.font(14)).lineSpacing(3).opacity(0.8) }
                }
                .foregroundStyle(Theme.bg)
                .padding(.vertical, 9).padding(.horizontal, 13)
                .background(Theme.text, in: RoundedRectangle(cornerRadius: 16))
                .shadow(color: .black.opacity(0.4), radius: 25, y: 18)
                .scaleEffect(0.6 + 0.4 * pop, anchor: place.above ? .bottomLeading : .topLeading)
                .opacity(min(1, pop * 1.5))
                .accessibilityElement(children: .combine)
            }
            if let controls { controls }
        }
        .frame(width: place.columnWidth, alignment: .leading)
        .fixedSize(horizontal: false, vertical: true)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { h in if abs(columnHeight - h) > 1 { columnHeight = h } }
        .offset(x: pos.x + place.columnLeft - place.x, y: top)
    }
}

extension Path {
    // Core's absolute M/L/C/Q/Z segments: the guide owl and the link card logos.
    init(segments: [[OwlNumber]]) {
        self.init()
        for s in segments {
            guard case .op(let op)? = s.first else { continue }
            let n = s.dropFirst().compactMap { if case .n(let v) = $0 { v } else { nil } }
            func pt(_ i: Int) -> CGPoint { CGPoint(x: n[i], y: n[i + 1]) }
            switch op {
            case "M": move(to: pt(0))
            case "L": addLine(to: pt(0))
            case "C": addCurve(to: pt(4), control1: pt(0), control2: pt(2))
            case "Q": addQuadCurve(to: pt(2), control: pt(0))
            default: closeSubpath()
            }
        }
    }
}
