# Windows runner availability follow-up — 2026-12-14

检查时间：2026-12-14 09:07 UTC。检查方式：`rex hosts check --json`，只查询已登记 host 的可达状态；未向主机发送项目命令。

- `BFS-windows` 返回 `unreachable_from_here`，原因是当前非交互式 SSH 身份认证被拒绝，无法提示输入凭据。该结果只证明本次连接没有通过认证，不代表 Windows 主机或 RDP 服务已关闭。
- `server-node` 返回 `down`，SSH 侧没有发现非交互 shell 可用的 Rex。没有安装 Rex，也没有更改任何 host、SSH 或密钥配置。
- 因此本机仍不能在 Windows 原生 runner 上执行当前源码的 Windows UI/单元测试或实际 RDP endpoint 验收。已有 Windows 交叉编译和合成 UI 检查仍按原范围记录，不能替代原生执行。

后续解除条件：提供可由非交互 SSH 使用的 Windows runner 身份，或指定另一台已授权 Windows runner；再绑定本轮源码 revision 运行 Windows 原生测试与构建。RDP endpoint 认证、证书和会话实验仍需单独通过真实 endpoint 安全门槛。
