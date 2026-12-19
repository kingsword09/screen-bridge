# 兼容 endpoint 只读复核跟进

观察时间：2026-12-15T01:14Z。工作树 HEAD `abc37f2`，未提交改动保留。

- 受控 Mac Screen Sharing：仅运行单目标 RFB probe，连接超时；未收到 banner、未选择安全类型、未发送凭据、未请求 framebuffer 或启动会话。脱敏 JSON：[apple-rfb-probe-2026-12-15-resume.json](apple-rfb-probe-2026-12-15-resume.json)。
- 登记 Windows RDP host：仅执行 TCP connect，2 秒超时；未发送 RDP 协议数据、未开始 CredSSP/NLA、未发送凭据。
- 这次超时仍不能判断主机服务、Windows edition、防火墙或路由原因；不构成 RDP/RFB 兼容性、首帧、输入或加密验收。Windows RDP endpoint 与 Apple endpoint 任务继续 pending。
