//
//  NasClientMacUITests.swift
//  NasClientMacUITests
//
//  Created by Lukas F. Kmentt on 2026/07/30.
//

import XCTest

final class NasClientMacUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    @MainActor
    func testAuthenticationAndThemeToggleAreAccessible() throws {
        let app = XCUIApplication()
        app.launchArguments.append("-ui-testing")
        app.launch()

        XCTAssertTrue(app.staticTexts["Nas Client"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.textFields["auth.email"].exists)
        XCTAssertTrue(app.secureTextFields["auth.password"].exists)

        let toggle = app.buttons["theme.toggle"]
        XCTAssertTrue(toggle.exists)
        toggle.click()
        XCTAssertTrue(toggle.exists)

        app.buttons["auth.registerMode"].click()
        XCTAssertTrue(app.textFields["auth.verificationCode"].exists)
        XCTAssertTrue(app.buttons["auth.sendCode"].exists)

        app.buttons["auth.mode"].click()
        let resetMode = app.buttons["auth.resetMode"]
        XCTAssertTrue(resetMode.waitForExistence(timeout: 2))
        resetMode.click()
        XCTAssertTrue(app.buttons["auth.loginMode"].waitForExistence(timeout: 2))
    }

    @MainActor
    func testClickingFileRowContentSelectsTheRow() throws {
        let app = XCUIApplication()
        app.launchArguments.append("-ui-testing-files")
        app.launch()

        let row = app.descendants(matching: .any)["file.row.main.c"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))

        row.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).click()
        let startedAt = ProcessInfo.processInfo.systemUptime

        XCTAssertTrue(
            app.buttons["selection.move"].waitForExistence(timeout: 0.25),
            "点击文件行中央后应立即显示所选项目操作栏"
        )
        XCTAssertLessThan(
            ProcessInfo.processInfo.systemUptime - startedAt,
            0.4,
            "单击选择不应等待系统双击判定周期"
        )
        XCTAssertEqual(row.value as? String, "已选择")

        app.textFields["files.search"].click()

        XCTAssertEqual(
            row.value as? String,
            "已选择",
            "焦点移到搜索框后文件行应保持选中状态"
        )
    }

    @MainActor
    func testDoubleClickingEditableFileStillOpensEditor() throws {
        let app = XCUIApplication()
        app.launchArguments.append("-ui-testing-files")
        app.launch()

        let row = app.descendants(matching: .any)["file.row.main.c"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))

        row.doubleClick()

        XCTAssertTrue(
            app.buttons["editor.save"].waitForExistence(timeout: 2),
            "双击可编辑文件后应打开文本编辑器"
        )
    }

    @MainActor
    func testCommandClickSelectsMultipleRows() throws {
        let app = XCUIApplication()
        app.launchArguments.append("-ui-testing-files")
        app.launch()

        let file = app.descendants(matching: .any)["file.row.main.c"]
        let folder = app.descendants(matching: .any)["file.row.Screenshots"]
        XCTAssertTrue(file.waitForExistence(timeout: 5))
        XCTAssertTrue(folder.exists)

        file.click()
        XCUIElement.perform(withKeyModifiers: .command) {
            folder.click()
        }

        XCTAssertTrue(app.staticTexts["已选择 2 项"].waitForExistence(timeout: 1))
        XCTAssertEqual(file.value as? String, "已选择")
        XCTAssertEqual(folder.value as? String, "已选择")
    }

    @MainActor
    func testLaunchPerformance() throws {
        // This measures how long it takes to launch your application.
        measure(metrics: [XCTApplicationLaunchMetric()]) {
            let app = XCUIApplication()
            app.launchArguments.append("-ui-testing")
            app.launch()
        }
    }
}
