# Tasks

## 1. 上游基线与品牌

- [x] 1.1 新增上游来源说明，记录 uulan `90c7dda`、MIT 许可和保留第三方许可义务；核对文件与上游 LICENSE/提交信息一致。
- [x] 1.2 编写 ScreenBridge 项目 README，说明四种桌面组合、移动控制端、构建前置条件、当前明文局域网限制和未实现能力；用仓库代码与协议文档逐项核实描述。
- [x] 1.3 将桌面和移动安装包的用户可见名称、显示名及项目身份改为 ScreenBridge；检查 Info.plist、Android/iOS 清单和 UI 不再向用户显示 uulan 产品名，同时不重命名内部 FFI 符号。

## 2. 能力与安全边界

- [x] 2.1 在“允许被控”页面和连接状态旁加入醒目的未加密提示，写清只限可信局域网、禁止端口映射公网；检查桌面被控页、iOS/Android 关于页的提示覆盖。
- [x] 2.2 保持现有 H.264/HEVC 协商和移动控制端行为；确认 HEVC 不可用时桌面编码器回退 H.264、Android 会清除不兼容 HEVC 设置，iOS/Android 仍仅作为控制端。
- [x] 2.3 运行 Rust 核心与 UI 测试：`cargo test -p uulan-core` 79 项通过，`cargo test -p uulan-ui` 11 项通过、1 项上游网络测试 ignored。macOS/iOS 自测因缺完整 Xcode（仅有 Command Line Tools）未能启动；Android 单测因缺 Build Tools 36.0.0 且代理访问 Google SDK 返回 405 未能启动。
- [x] 2.4 运行 `openspec validate bootstrap-screenbridge-foundation --strict`，修正规格、场景或结构问题，确保 change 可以独立验收。

## 3. 独立提交

- [x] 3.1 检查本 change 的 Git diff 只包含基线导入、产品身份、明文告知和对应 OpenSpec 工件，再创建一个描述清楚的独立 Git commit。
