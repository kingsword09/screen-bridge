import PhotosUI
import ReplayKit
import SwiftUI
import UIKit
import ScreenBridgeAppleCore

struct SettingsView: View {
    @ObservedObject var appState: AppState
    @State private var pickedPrivacyPhoto: PhotosPickerItem?
    @State private var hasPrivacyImage = MobileBridge.hasPrivacyImage()
    @State private var privacyImageMessage: String?
    @StateObject private var broadcastHost = BroadcastHostController()
    @State private var broadcastPassword = ""

    private var settingsBinding: Binding<ScreenBridgeConnectionSettings> {
        Binding(
            get: { appState.connectionSettings },
            set: { appState.connectionSettings = $0 }
        )
    }

    var body: some View {
        Form {
            Section("允许被控（实验）") {
                Text(appState.mobileHostCapabilities.limitation)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                ForEach(appState.mobileHostCapabilities.capabilities) { capability in
                    VStack(alignment: .leading, spacing: 3) {
                        HStack {
                            Text(capability.id)
                                .font(.subheadline.weight(.medium))
                            Spacer()
                            Text(capability.availability == .unsupported ? "不支持" : capability.availability == .requiresPermission ? "需授权" : "可用")
                                .font(.caption)
                                .foregroundStyle(capability.availability == .available ? .green : .secondary)
                        }
                        Text(capability.reason)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                Text("iOS 需要 ReplayKit Broadcast Extension 和系统录屏确认；系统不允许对任意 App 注入远程键盘鼠标。")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                HStack {
                    Text("ScreenBridge 屏幕广播")
                    Spacer()
                    Text(broadcastHost.stateLabel)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                }
                SecureField("本次广播密码（至少 8 字节）", text: $broadcastPassword)
                    .textContentType(.newPassword)
                    .disabled(broadcastHost.isActive)
                Button("准备屏幕广播") {
                    broadcastHost.prepare(password: broadcastPassword)
                    broadcastPassword = ""
                }
                .disabled(broadcastHost.isActive || broadcastPassword.utf8.count < 8)
                if broadcastHost.prepared || broadcastHost.isActive {
                    ReplayKitBroadcastPicker(extensionBundleIdentifier: "io.github.kingsword09.screenbridge.broadcast")
                        .frame(height: 48)
                    Button("停止屏幕广播", role: .destructive) { broadcastHost.stop() }
                }
                if let message = broadcastHost.message { Text(message).font(.caption).foregroundStyle(.secondary) }
                if let sample = broadcastHost.snapshot, sample.encodedFrames > 0 {
                    Text("H.264 \(sample.width)×\(sample.height) · 本地编码 \(sample.encodedFrames) 帧 · 发送接受 \(sample.acceptedFrames) 帧")
                        .font(.caption.monospacedDigit())
                }
                Text("实验视频共享：长边不超过 1280、短边不超过 720，最高 30 fps、4 Mbit/s。系统会显示录屏指示；屏幕内容可能包含个人信息。音频、远程输入和完整端到端延迟尚未实现或验证，后台、锁屏与功耗仍待真机验收。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Section {
                Picker("默认分辨率", selection: settingsBinding.resolution) {
                    ForEach(ScreenBridgeResolution.allCases) { r in
                        Text(r.label).tag(r)
                    }
                }

                Picker("默认帧率", selection: settingsBinding.fps) {
                    ForEach(ScreenBridgeConnectionSettings.fpsChoices, id: \.self) { f in
                        Text("\(f) fps").tag(f)
                    }
                }

                Picker("默认画质", selection: settingsBinding.quality) {
                    ForEach(ScreenBridgeQuality.allCases) { q in
                        Text(q == .custom ? "自定义（\(appState.connectionSettings.customMbps) Mbit/s）" : q.label)
                            .tag(q)
                    }
                }

                if appState.connectionSettings.quality == .custom {
                    VStack(alignment: .leading) {
                        HStack {
                            Text("自定义码率")
                            Spacer()
                            Text("\(appState.connectionSettings.customMbps) Mbit/s")
                                .foregroundStyle(.secondary)
                                .monospacedDigit()
                        }
                        Slider(
                            value: Binding(
                                get: { Double(appState.connectionSettings.customMbps) },
                                set: {
                                    var s = appState.connectionSettings
                                    s.customMbps = Int($0.rounded())
                                    appState.connectionSettings = s
                                }
                            ),
                            in: 2...400,
                            step: 2
                        )
                    }
                }

                let hevcAvail = hevcDecodeSupported()
                let codecChoices = ScreenBridgeCodecPref.allCases.filter { hevcAvail || $0 != .hevc }
                Picker("编码偏好", selection: settingsBinding.codec) {
                    ForEach(codecChoices) { c in
                        Text(c.label).tag(c)
                    }
                }
                if !hevcAvail {
                    HStack {
                        Text("HEVC (H.265)")
                            .foregroundStyle(.secondary)
                        Spacer()
                        Text("本机不支持硬解")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                let allow444 = hevc444Supported() && appState.connectionSettings.codec != .h264
                if allow444 {
                    Toggle("4:4:4 清晰文字（办公/代码）", isOn: settingsBinding.chroma444)
                } else {
                    HStack {
                        Text("4:4:4 清晰文字（办公/代码）")
                            .foregroundStyle(.secondary)
                        Spacer()
                        Text(appState.connectionSettings.codec == .h264 ? "仅 H.265 支持" : "本机不支持")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            } header: {
                Text("画面与编码")
            } footer: {
                Text("自动编码会在 4K 及以上或启用 4:4:4 时优先使用 HEVC，其余低延迟场景使用 H.264。")
            }

            Section("功能与会话") {
                Picker("网络路径", selection: settingsBinding.networkPath) {
                    ForEach(ScreenBridgeNetworkPath.allCases) { path in
                        Text(path.label).tag(path)
                    }
                }
                Toggle("传输系统声音", isOn: settingsBinding.audio)
                Toggle("剪贴板同步（文本与文件通知）", isOn: settingsBinding.clipboard)
                Toggle("光标画进视频", isOn: settingsBinding.cursorInVideo)
                Toggle("控制 Windows 时 ⌘ 与 Control 互换", isOn: settingsBinding.swapCtrlCmd)
                Toggle("默认显示性能统计", isOn: Binding(
                    get: { appState.showStats },
                    set: { appState.showStats = $0 }
                ))

                PhotosPicker(selection: $pickedPrivacyPhoto, matching: .images) {
                    HStack {
                        Text("隐私屏图片")
                            .foregroundStyle(.primary)
                        Spacer()
                        Text(hasPrivacyImage ? "已设置（更换）" : "默认黑屏（选图）")
                            .foregroundStyle(.secondary)
                    }
                }
                .onChange(of: pickedPrivacyPhoto) { item in
                    guard let item else { return }
                    pickedPrivacyPhoto = nil
                    Task {
                        guard let raw = try? await item.loadTransferable(type: Data.self),
                              let jpeg = SessionViewModel.encodePrivacyJPEG(raw)
                        else {
                            await MainActor.run { privacyImageMessage = "读取图片失败，请选择其他图片" }
                            return
                        }
                        let err = MobileBridge.setPrivacyImage(jpeg)
                        await MainActor.run {
                            if let err {
                                privacyImageMessage = err
                            } else {
                                hasPrivacyImage = true
                                privacyImageMessage = nil
                            }
                        }
                    }
                }

                if hasPrivacyImage {
                    Button("恢复隐私屏黑屏", role: .destructive) {
                        if let err = MobileBridge.setPrivacyImage(nil) {
                            privacyImageMessage = err
                        } else {
                            hasPrivacyImage = false
                            privacyImageMessage = nil
                        }
                    }
                }

                if let msg = privacyImageMessage {
                    Text(msg)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
            .onAppear {
                hasPrivacyImage = MobileBridge.hasPrivacyImage()
            }
            .task {
                while !Task.isCancelled {
                    broadcastHost.refresh()
                    try? await Task.sleep(nanoseconds: 750_000_000)
                }
            }

            Section {
                Picker("默认操控模式", selection: $appState.mobilePrefs.defaultInputMode) {
                    ForEach(TouchInputMode.allCases) { mode in
                        Text(mode.label).tag(mode)
                    }
                }
                Text(appState.mobilePrefs.defaultInputMode.description)
                    .font(.caption)
                    .foregroundStyle(.secondary)

                VStack(alignment: .leading) {
                    HStack {
                        Text("触控板指针灵敏度")
                        Spacer()
                        Text(String(format: "%.1fx", appState.mobilePrefs.pointerSensitivity))
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                    Slider(value: $appState.mobilePrefs.pointerSensitivity, in: 0.5...2.5, step: 0.1)
                }

                Toggle("自然滚动方向", isOn: $appState.mobilePrefs.naturalScroll)
                Toggle("显示本地虚拟光标", isOn: $appState.mobilePrefs.showTouchCursor)
                Toggle("点击触觉反馈", isOn: $appState.mobilePrefs.hapticFeedback)
                Toggle("会话期间保持屏幕常亮", isOn: $appState.mobilePrefs.keepScreenAwake)
            } header: {
                Text("移动端操控")
            }

            Section("外观") {
                Picker("主题外观", selection: Binding(
                    get: { appState.appearance },
                    set: { appState.appearance = $0 }
                )) {
                    ForEach(AppAppearance.allCases) { a in
                        Text(a.label).tag(a)
                    }
                }
            }
        }
        .navigationTitle("设置")
    }
}

private struct ReplayKitBroadcastPicker: UIViewRepresentable {
    let extensionBundleIdentifier: String

    func makeUIView(context: Context) -> RPSystemBroadcastPickerView {
        let picker = RPSystemBroadcastPickerView(frame: .zero)
        picker.preferredExtension = extensionBundleIdentifier
        picker.showsMicrophoneButton = false
        return picker
    }

    func updateUIView(_ uiView: RPSystemBroadcastPickerView, context: Context) {
        uiView.preferredExtension = extensionBundleIdentifier
    }
}
