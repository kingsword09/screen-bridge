# iOS 签名与设备可用性预检 — 2026-12-14T12:54Z

本轮仅做本机钥匙串、provisioning profile 元数据和 Xcode device inventory 的只读检查；没有安装、启动、配对、重启或授权 iOS 应用。

| 检查 | 结果 |
|---|---|
| Apple Development signing identity | 0；Developer ID Application identity 1，与 iOS device signing 不匹配 |
| 本机 provisioning profiles | 2 个均未过期，但都不匹配 `io.github.kingsword09.screenbridge` App 或 `.broadcast` Extension；都没有 App Group entitlement，虽有 shared-keychain entitlement |
| iOS 设备 | Xcode 列出两台 iPhone 12：一台 paired/available，一台 unavailable |
| ReplayKit 实测 | 未执行；缺少匹配 App/Extension bundle IDs、App Group、共享 Keychain 的 Apple Development signing/profile |

profile 检查只输出 bundle 匹配、entitlement 类型、过期状态与证书数量；未输出 profile 名称、Team ID、设备 UDID 或证书内容。设备仅做 `xcrun devicectl list devices` 枚举。本结果解释了为什么现有 iOS simulator/fixture build 不能转成 iPhone 12 ReplayKit 验收，也不授权尝试替换签名、改 bundle/profile 或安装应用。
