import Foundation
import AVFoundation
import CoreGraphics
import ApplicationServices
import AppKit

/// 系统隐私权限检查（只查当前进程/App 自己的 TCC 状态；授权弹窗只能由用户在界面上主动触发）。
public enum PermissionChecker {

    // MARK: 麦克风

    /// authorized / denied / not_determined / restricted
    public static func microphoneStatus() -> String {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: return "authorized"
        case .denied: return "denied"
        case .restricted: return "restricted"
        case .notDetermined: return "not_determined"
        @unknown default: return "not_determined"
        }
    }

    /// 触发系统麦克风授权弹窗（仅当 notDetermined 时会弹）
    public static func requestMicrophone() async -> Bool {
        await AVCaptureDevice.requestAccess(for: .audio)
    }

    // MARK: 屏幕录制

    public static func screenRecordingGranted() -> Bool {
        CGPreflightScreenCaptureAccess()
    }

    /// 触发屏幕录制授权提示（首次调用会把 App 加进系统设置列表并弹提示）
    @discardableResult
    public static func requestScreenRecording() -> Bool {
        CGRequestScreenCaptureAccess()
    }

    // MARK: 辅助功能

    public static func accessibilityTrusted() -> Bool {
        AXIsProcessTrusted()
    }

    /// 弹出辅助功能授权提示（带“打开系统设置”按钮）
    public static func promptAccessibility() {
        let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
        _ = AXIsProcessTrustedWithOptions([key: true] as CFDictionary)
    }

    // MARK: 汇总

    public static func snapshot() -> [String: String] {
        [
            "microphone": microphoneStatus(),
            "screenRecording": screenRecordingGranted() ? "granted" : "denied",
            "accessibility": accessibilityTrusted() ? "trusted" : "denied"
        ]
    }

    // MARK: 系统设置面板

    public enum SettingsPane: String {
        case microphone = "Privacy_Microphone"
        case screenRecording = "Privacy_ScreenCapture"
        case accessibility = "Privacy_Accessibility"
    }

    public static func openSystemSettings(_ pane: SettingsPane) {
        let urlString = "x-apple.systempreferences:com.apple.preference.security?\(pane.rawValue)"
        if let url = URL(string: urlString) {
            NSWorkspace.shared.open(url)
        }
    }
}