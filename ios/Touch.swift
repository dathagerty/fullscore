import XCTest

/// Uses the app as fingers do, on a simulated device. The app draws itself, so everything is found
/// by the names it gives to VoiceOver.
final class Touch: XCTestCase {
    let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        app.launch()
    }

    func find(_ name: String, _ wait: TimeInterval = 10) -> XCUIElement {
        let all = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", name))
        XCTAssert(all.firstMatch.waitForExistence(timeout: wait), "No \(name) in: \(seen())")
        return all.firstMatch
    }

    /// Everything on the screen that has a name, and where.
    func seen() -> String {
        app.debugDescription.split(separator: "\n").filter { $0.contains("label:") }.map { line in
            line.replacingOccurrences(of: "0x[0-9a-f]+, ", with: "", options: .regularExpression).trimmingCharacters(in: .whitespaces)
        }.joined(separator: "\n")
    }

    func until(_ what: String, _ seconds: Double = 15, _ happened: () -> Bool) {
        let end = Date().addingTimeInterval(seconds)
        while !happened() {
            if Date() > end { return XCTFail("\(what) didn't happen: \(seen())") }
            Thread.sleep(forTimeInterval: 0.3)
        }
    }

    /// The script around this looks at the file it leaves.
    func test1WritesANoteAndKeepsIt() {
        let undo = find("Undo")
        XCTAssertFalse(undo.isEnabled, "There is something to undo before anything was done")
        find("Write").tap()
        // Not every place is on a staff.
        for y in stride(from: 0.25, to: 0.65, by: 0.05) where !undo.isEnabled {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: y)).tap()
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTAssert(undo.isEnabled, "Touching the staves wrote nothing")
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 3)
        app.terminate()
        app.launch()
        _ = find("Write")
    }

    func test2Plays() {
        find("Play").tap()
        _ = find("Pause", 30)
        Thread.sleep(forTimeInterval: 3)
        find("Pause").tap()
        _ = find("Play")
    }

    func test3Turns() {
        for way in [UIDeviceOrientation.landscapeLeft, .portrait] {
            XCUIDevice.shared.orientation = way
            until("Filling the turned screen") {
                let (all, fit, write, menu) = (app.frame, find("Fit").frame, find("Write").frame, find("Score menu").frame)
                let turned = (all.width > all.height) == way.isLandscape
                let filled = fit.maxX > all.width * 0.8 && fit.maxX <= all.width && write.maxY > all.height * 0.6 && write.maxY <= all.height
                // A phone on its side has its camera beside the bars, not above them.
                let clear = UIDevice.current.userInterfaceIdiom == .pad || (way.isLandscape ? menu.minX > 40 && menu.minY < 40 : menu.minX < 40)
                return turned && filled && clear
            }
        }
    }

    /// The script looks for the copy too. The message that it was saved goes by while a slow machine is
    /// still looking.
    func test4SavesACopy() {
        find("Score menu").tap()
        find("Save a copy…").tap()
        let save = app.buttons["Save"]
        XCTAssert(save.waitForExistence(timeout: 30), "No picker: \(seen())")
        save.tap()
        until("Saving", 90) { !save.exists }
        // The sheet goes before the file is there, and the next test would stop the app at once.
        let said = NSPredicate(format: "label BEGINSWITH 'Saved'")
        _ = app.descendants(matching: .any).matching(said).firstMatch.waitForExistence(timeout: 45)
    }

    func test5OffersFilesToOpen() {
        find("Score menu").tap()
        find("Open a file…").tap()
        let any = NSPredicate(format: "label IN {'Cancel', 'Browse', 'Recents'}")
        until("Showing the files", 30) { app.descendants(matching: .any).matching(any).count > 0 }
    }
    /// Our folder is in the Files app, and a score touched there opens here: that one, and not a copy.
    /// The script looks which one is open.
    func test6OpensFromTheFilesApp() {
        XCUIDevice.shared.press(.home)
        let files = XCUIApplication(bundleIdentifier: "com.apple.DocumentsApp")
        files.launch()
        func touch(_ names: String, _ wait: TimeInterval, _ must: Bool = true) {
            let all = files.descendants(matching: .any).matching(NSPredicate(format: names))
            let found = all.firstMatch.waitForExistence(timeout: wait)
            XCTAssert(found || !must, "No \(names) in: \(files.debugDescription)")
            // By its icon, as a folder doesn't open when its name is touched.
            let row = files.cells.matching(NSPredicate(format: names)).firstMatch
            if found && row.exists && row.isHittable {
                row.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)).tap()
                return
            }
            // The last is the innermost, or the one in front.
            if found, let it = all.allElementsBoundByIndex.last(where: { $0.isHittable }) { it.tap() }
        }
        let place = "label BEGINSWITH 'On My iP'"
        if !files.descendants(matching: .any).matching(NSPredicate(format: place)).firstMatch.waitForExistence(timeout: 10) {
            // A phone goes back to all the places when this is touched again.
            touch("label == 'Browse'", 20)
            touch("label == 'Browse'", 5, false)
        }
        touch(place, 20)
        touch("label BEGINSWITH 'Fullscore'", 20)
        touch("label BEGINSWITH 'Overture for a Winter Morning copy'", 20)
        XCTAssert(app.wait(for: .runningForeground, timeout: 30), "Fullscore didn't come: \(files.debugDescription)")
        _ = find("Write")
        Thread.sleep(forTimeInterval: 10)
    }
}
