// swift-tools-version:5.9
import PackageDescription

// ScreenBridgeAppleCore: cross-Apple (macOS + iOS/iPadOS) viewer protocol, video/audio pipeline,
// scancode/UI models and reconnect coordinator.
// ScreenBridgeMac: the Mac host and viewer, as a static library for the ScreenBridge Rust app
// (client/, which links it from build.rs).
let package = Package(
    name: "ScreenBridgeHost",
    platforms: [.macOS(.v13), .iOS(.v16)],
    products: [
        .library(name: "ScreenBridgeAppleCore", targets: ["ScreenBridgeAppleCore"]),
        .library(name: "ScreenBridgeMac", type: .static, targets: ["ScreenBridgeMac"]),
    ],
    targets: [
        // The C interface of the Rust functions Swift calls (crates/mobile-ffi, client/src/mac).
        .target(name: "CScreenBridge", path: "Sources/CScreenBridge"),
        // CoreGraphics' private virtual display, for a Mac host with no display (VirtualScreen.swift).
        .target(
            name: "CVirtualDisplay",
            path: "Sources/CVirtualDisplay",
            linkerSettings: [.linkedFramework("CoreGraphics"), .linkedFramework("Foundation")]
        ),
        .target(
            name: "ScreenBridgeAppleCore",
            dependencies: [
                .target(name: "CScreenBridge", condition: .when(platforms: [.macOS])),
            ],
            path: "Sources/ScreenBridgeAppleCore",
            linkerSettings: [
                .linkedFramework("AVFoundation"),
                .linkedFramework("CoreMedia"),
                .linkedFramework("CoreVideo"),
                .linkedFramework("VideoToolbox"),
            ]
        ),
        .target(
            name: "ScreenBridgeMac",
            dependencies: ["CScreenBridge", "CVirtualDisplay", "ScreenBridgeAppleCore"],
            path: "Sources/ScreenBridgeMac",
            linkerSettings: [
                .linkedFramework("ScreenCaptureKit"),
                .linkedFramework("VideoToolbox"),
                .linkedFramework("CoreMedia"),
                .linkedFramework("CoreVideo"),
                .linkedFramework("AppKit"),
                .linkedFramework("IOKit"),
                .linkedFramework("SystemConfiguration"),
            ]
        ),
    ]
)
