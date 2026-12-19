# Connectivity container manifest digest record — 2026-12-14

采集时间：2026-12-14 09:57 UTC。读取方式：对 Docker Registry v2 manifest endpoint 做只读 HTTPS 请求，使用公开 pull token；没有拉取、运行或修改任何镜像。多架构 manifest digest 绑定到当前 Dockerfile/Compose 的 tag 与 digest 引用。

| 引用 | registry manifest digest | 当前声明位置 |
|---|---|---|
| `caddy:2.10-alpine` | `sha256:4c6e91c6ed0e2fa03efd5b44747b625fec79bc9cd06ac5235a779726618e530d` | `deploy/connectivity/compose.yml` |
| `coturn/coturn:4.6.3` | `sha256:71c3c990283385567f11794ee692e3a47b66fd9b0bb39e42afbe776e331dd888` | `deploy/connectivity/compose.yml` |
| `rust:1.91-bookworm` | `sha256:c1e5f19e773b7878c3f7a805dd00a495e747acbdc76fb2337a4ebf0418896b33` | `deploy/connectivity/Dockerfile` |
| `debian:bookworm-slim` | `sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e` | `deploy/connectivity/Dockerfile` |

该记录只证明采集时公开 registry 返回了这些 manifest digest，并不证明镜像层来源、构建 provenance、OS 包许可证、漏洞状态或生产 registry 镜像权限。镜像更新时必须重新读取 digest、更新 Dockerfile/Compose、重新运行清单验证与生产预检；生产部署仍需独立审阅。
