# 2026-12-12 本地证书预检与 TLS fixture 记录

## Scope

源码基线为 `829ea1a` 加当前未提交的证书预检、测试与手册；执行环境为 Python 3.15.2、OpenSSL 4.1.0。测试只生成和使用临时自签证书及匹配私钥，所有文件由 TemporaryDirectory 删除。没有读取、重载或变更操作员生产服务、真实 DNS、ACME 账户、证书或 TURN 密钥。

preflight.py 的结果范围为 static_configuration_only。下面的 TLS fixture 使用 loopback 随机端口及 Python 标准库协议 stub；它不是 Caddy 或 coturn，也不包含真实证书自动化、TURN allocation、ICE/PAKE、外部网络或生产告警投递。因此 OpenSpec task 3.3 保持未完成。

## Commands

```sh
python3 -m unittest discover -s deploy/connectivity -p 'test_preflight.py' -v
python3 -m unittest discover -s deploy/connectivity -p 'test_*.py'
```

本次分别为 9 项和 17 项通过。完整测试集合还包含先前的 probes/recovery 单测；这里没有重复启动 Compose 栈。

## Observations

| 检查 | 实际结果 | 证据边界 |
|---|---|---|
| 默认有效期窗口 | 60 天自签证书通过；2 天证书返回 certificate_expires_soon，severity=warning、status=fail、ready=false | 本地证书文件，不是服务实际证书 |
| HTTPS 与 TURN 分别检查 | 只把一个角色换成 2 天证书时，该角色失败，另一个仍通过；中文提示明确对应角色 | 不输出 DNS/SAN 或文件内容 |
| 可调窗口 | 同一 2 天证书在显式 1 天窗口下通过 | 用于验证参数，不作为续期失败时降低门槛的操作建议 |
| 已过期 | 推进检查时钟后，返回 certificate_expired 和失败状态 | 检查时钟 fixture，不改变主机时钟 |
| 参数边界 | 0、负数、3651、布尔值、浮点值拒绝；无效窗口不执行证书解析 | Python API 的整数类型及范围检查；CLI 接受整数输入 |
| CLI 集成 | 默认窗口退出 1；显式 1 天窗口退出 0；0 天窗口退出 1；stdout 是有效脱敏 JSON，stderr 为空 | 调用真实 preflight CLI；Compose CLI 为本地可执行 fixture，不证明 Compose 服务 |
| WSS TLS 更新与回滚 | 默认受信任链/主机名校验的 TLS 握手通过，WebSocket 101 与 Sec-WebSocket-Accept 正确；叶证书指纹在旧→新时变化、回滚时恢复 | 本地 WSS 协议 stub，不是 Caddy/真实 WSS deployment |
| STUN-over-TLS 更新与回滚 | 默认受信任链/主机名校验的 TLS 握手通过，STUN Binding transaction 匹配；证书指纹变化/恢复与 WSS 相同 | 本地 STUN-over-TLS stub，不证明 coturn、TURN credential/allocation 或 relay |
| 输出脱敏 | 测试断言 JSON 不包含共享密钥、私密 IP、DNS 名、临时路径、PEM 或私钥标记 | 不保留原始证书、指纹、握手或服务日志 |

fixture 的 WSS header 读取设置字节上限，并在 EOF/超时时退出；测试失败不会无界等待已关闭连接。

## Remaining acceptance

操作员仍须在真实测试/预生产部署执行证书续期和回滚，分别验证 Caddy WSS 与 coturn TURN TLS 实际呈现的链、SAN、有效期和叶证书变化，确认新连接与 TURN allocation/relay-only 会话可用，并验证临近到期告警实际投递。步骤与失败处置见 [证书续期手册](../../../../deploy/connectivity/CERTIFICATES.md)。以上本地检查不能代替这些证据。
