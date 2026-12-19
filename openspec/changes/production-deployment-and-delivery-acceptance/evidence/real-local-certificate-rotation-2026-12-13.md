# 真实隔离服务证书替换与回滚记录

## Scope

此文件按当前任务日期 2026-12-13 归档。执行机实际报告的 UTC 时间为 2026-12-12T19:27:18+00:00；该时间直接来自运行结果，没有改动系统时钟。结构化结果见 [JSON](real-local-certificate-rotation-2026-12-13.json)。

测试使用真实 Caddy 2.10、coturn 4.6.3 和当前工作树 Rust signaling Linux 二进制，运行在唯一命名的 Docker Compose 测试项目。网络为 internal，所有服务均无宿主 published ports；服务以非 root 用户运行、read-only 文件系统与 no-new-privileges。测试 CA、叶证书、私钥、TURN shared secret 与 signaling 启动文件只存在于 0700 临时目录，私钥/配置文件为 0600、只读挂载。probe 仅挂载测试 CA 与脚本，不挂载 shared secret 或私钥；TURN 凭据来自真实 signaling 的配对响应，仅保存在 probe 内存。

这是一份真实本地测试部署的人工证书替换/回滚证据，不是协议 stub。公开 DNS、ACME 自动续期、外部客户端网络、告警外部投递、ICE direct/relay 与 ScreenBridge PAKE 均不属于本次范围；报告对这些项保持 not_checked。task 3.3 保持未完成，生产续期和外部告警投递仍需独立证据。

## Version binding

- signaling 二进制：当前工作树由 Rust 1.91-bookworm 执行 locked release build 产生的 Linux ELF，以只读挂载运行；SHA-256 为 46f043c29746e484fe9f72905bfe6788086d1051407c9f0d0c4c65944f49e5ec。
- 实测 runner SHA-256 为 d915a5fc34e96dafcfff00d19a8b37d152ae601d03a9a772782a37e21377f986；该值与最终执行时的 certificate_rotation.py 匹配。
- 本地镜像版本锁定为 caddy:2.10-alpine、coturn/coturn:4.6.3、python:3.12-slim-bookworm 和 debian:bookworm-slim；脚本要求镜像已经本地存在，不执行 pull 或 registry 登录。

## Execution and results

执行命令（仓库根目录）：

    python3 deploy/connectivity/certificate_rotation.py

脚本生成同一临时 CA 签署的两天 old 与六十天 new 叶证书。每阶段均从新的 TLS 连接读取 live 叶证书，验证正常信任链、DNS SAN、当前有效期，并与对应本地证书 SHA-256 比较；报告只输出匹配/变化/恢复的布尔值，不输出证书身份或私钥。

| 阶段 | 结果与证据 |
|---|---|
| 旧证书告警 | 同一实际挂载证书文件经过 preflight 证书检查器，HTTPS 与 TURN 独立产生 certificate_expires_soon/warning 并使 readiness 失败；推进检查时钟后三天产生 certificate_expired（不修改主机时钟） |
| 旧证书实际连接 | Caddy HTTPS 真实创建 signaling invite，host/viewer 经两个 WSS 101 连接收到 peer_ready；coturn TURNS 正常验证证书后使用真实 signaling 凭据完成 Allocate，校验响应 MESSAGE-INTEGRITY 与 relay/lifetime 字段 |
| 更新新证书 | 成对替换两服务 cert/key；新文件 readiness 通过；只 force-recreate Caddy/coturn 并检查容器 ID 改变，signaling 容器未重建；重新建立 WSS 与 TURNS Allocate 并确认 live leaf 全部匹配新证书 |
| 回滚 | 恢复仍有效的旧 cert/key，再次 force-recreate 两 TLS 服务；新的 WSS/TURNS Allocate 通过，live leaf 恢复原身份；因旧证书仍在十四天窗口内，readiness 如实继续告警而不是伪装完全就绪 |
| 清理 | down --volumes --remove-orphans 后检查唯一项目 label，无容器与网络残留；另一个只读复核确认 screenbridge-cert- 前缀残留容器 0、网络 0 |

最终 JSON 的六项检查均为 pass，ready=true、cleanup=completed；此 ready 只表示上述本地证书演练完成，不表示生产部署 readiness 或完整项目交付。

## Runtime corrections and tests

本地 Kiri runtime 的 Caddy/coturn 镜像在 cap_drop=ALL 时以 EPERM 类错误退出；network none 的 Caddy version 最小探针确认只移除该设置后可执行。本隔离测试因此仅对这两个服务保留 image 默认 capability 配置，仍保持非 root、read-only、no-new-privileges、internal 无 published ports；没有修改生产 Compose。coturn 使用 -c 文件配置，不能同时使用跳过配置文件的 -n。

针对性测试共 11 项通过，覆盖浅容器路径导入、JSON/JSONL Compose 状态、严格输出白名单、无 published ports/internal/nonroot 边界、coturn 读取配置、私密文件权限、partial start 后清理、down 异常仍继续核查及 early failure 的 Docker config 清理。真实运行证明了服务行为；这些 mock 测试只保护脚本边界，不单独作为 TLS/服务通过证据。

## Remaining acceptance

真实生产域名与 ACME 续期、生产证书链更新、运维告警系统实际投递和公网路径不由本次本地测试推导。手动替换只验证两服务可加载新证书及回滚，不声称 Caddy 自动 HTTPS 存储或 ACME issuer 已通过。后续生产维护按 [证书手册](../../../../deploy/connectivity/CERTIFICATES.md) 执行，并保留真实环境证据。
