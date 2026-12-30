import XCTest
import Foundation
@testable import VTCore

final class ToolLocatorTests: XCTestCase {
    func testExplicitPathsAreReturnedAsIs() {
        XCTAssertEqual(ToolLocator.resolve("/usr/bin/env"), "/usr/bin/env")
        XCTAssertTrue(ToolLocator.resolve("~/models/llama-server").hasPrefix("/"))
    }

    func testBareNameSearchesProvidedDirectories() throws {
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("tl-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let fake = tmp.appendingPathComponent("fake-tool-\(UUID().uuidString.prefix(6))")
        FileManager.default.createFile(atPath: fake.path, contents: Data("#!/bin/sh\n".utf8))
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: fake.path)

        let found = ToolLocator.searchExecutable(named: fake.lastPathComponent, in: [tmp.path])
        XCTAssertEqual(found, fake.path)
        XCTAssertNil(ToolLocator.searchExecutable(named: fake.lastPathComponent, in: ["/nonexistent-dir-xyz"]))
    }

    func testBareNameMissingReturnsOriginalName() {
        XCTAssertEqual(ToolLocator.resolve("definitely-not-a-real-tool-xyz", environment: ["PATH": "/nonexistent"]),
                       "definitely-not-a-real-tool-xyz")
    }

    func testDirectoryOfResolved() {
        XCTAssertEqual(ToolLocator.directory(ofResolved: "/opt/homebrew/bin/ffmpeg"), "/opt/homebrew/bin")
        XCTAssertNil(ToolLocator.directory(ofResolved: "ffmpeg"))
    }

    func testDefaultSettingsUseBareToolNames() {
        let s = AppSettings()
        XCTAssertEqual(s.engineBinary, "llama-server")
        XCTAssertEqual(s.whisperBinary, "whisper-cli")
        XCTAssertEqual(s.ffmpegPath, "ffmpeg")
    }
}