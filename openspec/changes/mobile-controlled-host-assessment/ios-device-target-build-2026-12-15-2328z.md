# iOS device target 未签名编译复验

观察时间：2026-12-14T23:28Z（上海时间 2026-12-15 07:28）。源码 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树含未提交改动。

执行：

```sh
cd mobile/ios
xcodegen generate --spec project.yml
xcodebuild -project ScreenBridgeIOS.xcodeproj -scheme ScreenBridgeIOS \
  -configuration Debug -sdk iphoneos -destination 'generic/platform=iOS' \
  CODE_SIGNING_ALLOWED=NO build
```

Xcode 26.2 / iPhoneOS SDK 26.2 构建成功。App 与 `ScreenBridgeBroadcast.appex` 均生成 arm64 Mach-O，ReplayKit/VideoToolbox/CoreMedia/CoreVideo 等 device target 链接步骤完成。当前构建明确为 unsigned：`codesign -dvv` 报告 code object not signed；未安装、未启动真机、未触发 ReplayKit picker，也没有宣称 iPhone 广播可用。

产物 SHA-256：App executable `48db9785e4ea8292e2feea3ff48ecdf85283d2397d749cb5b507eb0b6313e9f8`；Broadcast executable `d15770f17b11adf9b62cae38d4da1df43b552dfd237df898cfcf399d9fd55148`。该证据补足 device SDK 编译范围，不替代 Development identity、provisioning、DDI tunnel、真机 ReplayKit 生命周期、收流、后台/功耗或分发验收。
