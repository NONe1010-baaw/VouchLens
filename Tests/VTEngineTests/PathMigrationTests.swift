import XCTest
import Foundation
@testable import VTCore

final class PathMigrationTests: XCTestCase {
    private let legacyName = "Test" + "Lens"

    func testLegacyDirectoryIsMovedToNewName() throws {
        let fm = FileManager.default
        let parent = fm.temporaryDirectory.appendingPathComponent("vl-mig-\(UUID().uuidString)")
        try fm.createDirectory(at: parent, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: parent) }

        let legacy = parent.appendingPathComponent(legacyName, isDirectory: true)
        try fm.createDirectory(at: legacy, withIntermediateDirectories: true)
        try Data("hello".utf8).write(to: legacy.appendingPathComponent("marker.txt"))

        let result = AppPaths.migrateLegacyDirectory(named: "VouchLens", under: parent)

        XCTAssertEqual(result.lastPathComponent, "VouchLens")
        XCTAssertTrue(fm.fileExists(atPath: result.appendingPathComponent("marker.txt").path))
        XCTAssertFalse(fm.fileExists(atPath: legacy.path))
    }

    func testExistingNewDirectoryWinsAndLegacyIsUntouched() throws {
        let fm = FileManager.default
        let parent = fm.temporaryDirectory.appendingPathComponent("vl-mig-\(UUID().uuidString)")
        try fm.createDirectory(at: parent, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: parent) }

        let current = parent.appendingPathComponent("VouchLens", isDirectory: true)
        try fm.createDirectory(at: current, withIntermediateDirectories: true)
        let legacy = parent.appendingPathComponent(legacyName, isDirectory: true)
        try fm.createDirectory(at: legacy, withIntermediateDirectories: true)

        let result = AppPaths.migrateLegacyDirectory(named: "VouchLens", under: parent)

        XCTAssertEqual(result.path, current.path)
        XCTAssertTrue(fm.fileExists(atPath: legacy.path))
    }
}
