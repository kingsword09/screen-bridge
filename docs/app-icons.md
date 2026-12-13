# 应用图标导出

项目把两张 PNG 作为图标源文件。

- `assets/screenbridge-icon.png` 是带深色圆角背景的完整母版，适用于 Apple、Windows 和 Linux 的扁平图标资源。
- `assets/screenbridge-icon-foreground.png` 是透明前景层，供 Android adaptive icon 使用。它保留桥拱角色和两块屏幕，背景与地面阴影已经移除。

## 生成全部平台资源

导出脚本使用 Pillow。macOS 上如果存在 `/usr/bin/iconutil`，脚本还会生成 `.icns` 文件。

```sh
python3 -m venv /tmp/screenbridge-icon-venv
/tmp/screenbridge-icon-venv/bin/python -m pip install Pillow
/tmp/screenbridge-icon-venv/bin/python tools/generate-icons.py
```

默认输出目录是 `dist/icons`。替换母版后再次运行同一条命令即可重建导出物，也可以指定路径。

```sh
python3 tools/generate-icons.py \
  --source assets/screenbridge-icon.png \
  --foreground assets/screenbridge-icon-foreground.png \
  --out /tmp/screenbridge-icons
```

脚本生成以下资源。

```text
dist/icons/
├── android/
│   ├── drawable-*/ic_launcher_fg.png
│   ├── drawable/ic_launcher_bg.xml
│   ├── mipmap-*/ic_launcher.png
│   └── mipmap-anydpi-v26/ic_launcher.xml
├── apple/ScreenBridge-1024.png
├── linux/hicolor/*x*/apps/screenbridge.png
├── macos/AppIcon.iconset/icon_*.png
├── macos/ScreenBridge.icns
└── windows/ScreenBridge.ico
```

## 接入各平台

### Android

将 `dist/icons/android/` 的内容复制到 `mobile/android/app/src/main/res/`。脚本同时生成旧版扁平图标和 API 26 以上的 adaptive icon。前景层使用 108dp 画布，并把角色放在 Android 要求的 66dp 安全区内。Android 13 的单色主题图标需要另行提供单色前景层，脚本不会把彩色图标自动伪装成单色资源。

```sh
cp -R dist/icons/android/. mobile/android/app/src/main/res/
```

### iOS 和 iPadOS

把 `dist/icons/apple/ScreenBridge-1024.png` 放入 Xcode 的 `AppIcon` 资产目录 1024pt 槽位。Xcode 可以从单张 1024×1024 图片生成常用尺寸。

### macOS

在 macOS 上生成的 `dist/icons/macos/ScreenBridge.icns` 可以替换 `client/macos/AppIcon.icns`。项目的 `tools/package-mac.sh` 会把该文件复制进应用包。没有 macOS 的环境也可以生成 `.iconset`，之后在 macOS 上执行下面的命令完成转换。

```sh
iconutil -c icns -o ScreenBridge.icns AppIcon.iconset
```

### Windows

`dist/icons/windows/ScreenBridge.ico` 包含 16、24、32、48、64 和 256 像素条目。把它接入安装器脚本引用的 `.ico` 路径，再运行现有 Windows 打包流程。

### Linux

脚本生成 Freedesktop hicolor 目录结构。打包时把 `dist/icons/linux/hicolor/` 合并到 `/usr/share/icons/hicolor/` 或应用自己的图标根目录，并在 `.desktop` 文件中使用 `Icon=screenbridge`。PNG 是兼容性最好的选择。项目当前没有独立的 SVG 矢量源，因此脚本不会把 PNG 强行转换成 SVG。

## 检查导出物

```sh
find dist/icons -type f | sort
file dist/icons/apple/ScreenBridge-1024.png
file dist/icons/windows/ScreenBridge.ico
```

每次调整角色轮廓、背景或 Android 前景安全区后，都应重新生成导出物，并在 Android 模拟器、Xcode 预览、Windows 安装器和 Linux 桌面环境中检查小尺寸可读性。
