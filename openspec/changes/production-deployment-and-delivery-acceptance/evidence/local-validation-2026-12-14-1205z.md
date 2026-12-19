# 当前工作树验证记录（2026-12-14T12:05Z）

本记录绑定当前 dirty worktree 的可重复检查，不把本机结果升级为远端 CI、真实设备、公网、兼容 endpoint、签名发布或独立安全审阅证据。

## 结果

| 检查 | 结果 |
|---|---|
| `python3 -m unittest discover -s tools -p 'test_*.py'` | 164 passed，0 failed |
| `python3 -m unittest discover -s deploy/connectivity -p 'test_*.py'` | 53 passed，0 failed |
| `actionlint -ignore SC2046` | pass |
| `python3 tools/inventory_ci_supply_chain.py --require-immutable --verify-report evidence/ci-supply-chain-reference-inventory-2026-12-14.json` | `valid: true` |
| `openspec validate --all --strict` | 10/10 passed |
| `git diff --check` | pass |
| OpenSpec JSON 语法扫描 | 62 files valid |

工具回归覆盖发布身份、unsigned APK 缺签名分类、APK/DEX/native inventory、媒体工具、codec 离线边界、生产预检、证书/TURN 轮换和恢复边界。connectivity 回归覆盖本地 disposable Compose、WSS/STUN readiness、恢复、证书轮换和 TURN 轮换。供应链复验确认当前 workflow 的 26 次 action 引用固定到 commit SHA，4 个容器引用固定到 registry digest。

## 范围与未完成门槛

检查运行于分支 `codex/self-hosted-connectivity` 的未提交工作树；没有启动或修改真实设备、没有安装/授权/采集屏幕、没有登录 RDP/RFB endpoint、没有部署公网服务，也没有读取或输出 operator secret。结果不改变以下仍待真实证据的任务：4K/高刷新/AV1 真机媒体、ReplayKit/iOS 真机、Windows/Apple 兼容 endpoint、两个网络的公网 ICE direct/relay、生产恢复与外部告警、release signer/升级和独立安全审阅。
