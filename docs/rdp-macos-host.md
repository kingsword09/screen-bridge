# macOS RDP host 操作说明

ScreenBridge 的 macOS RDP host 是独立的桌面服务，供 Windows `mstsc.exe` 连接已登录的 Mac 主显示器。它与 ScreenBridge v3 的被控端、PAKE 密码、发现和 ICE/TURN 路径分开运行。

在「本机」页面的「Windows RDP 桌面服务」中输入本次运行使用的 RDP 用户名和密码，然后点击「启动 RDP」。凭据只保存在当前进程内存中，停止服务后由界面清空，不会写入 ScreenBridge 配置、日志、剪贴板或诊断包。服务默认绑定 `127.0.0.1:3389`。要让同一局域网中的 Windows 设备连接，必须勾选「允许局域网连接」并输入这台 Mac 的私网 IPv4 地址。公网地址、广播地址、回环地址和未明确选择的接口都会被拒绝。

服务要求 Screen Recording、Accessibility 和 Post Events 三项 macOS 权限。RDP 只有在 CredSSP/NLA 验证成功后才启动主显示器采集和 Quartz 输入。断开、停止、权限失败或服务退出时会释放捕获资源、所有键盘按键和鼠标按钮。

界面显示 RDP listener 的地址和 TLS 证书 SHA-256 指纹。Windows 首次连接出现自签证书提示时，应把 Windows 显示的证书指纹与 Mac 界面中的指纹通过可信渠道比对。服务只提供桌面 bitmap、键盘和鼠标。RemoteApp、EGFX、剪贴板、音频和驱动器重定向没有注册为可用能力。

真实验收应在授权的 Windows 10/11 设备上完成。记录 Windows build、ScreenBridge Mac app commit、连接地址、证书指纹、NLA 结果、首帧、键鼠输入、错误凭据、第二客户端拒绝以及停止后的资源释放。Swift fixture、loopback 自测和协议单元测试不能替代这项验收。
