# Gradle Actions 缓存模式与许可证范围复核（历史中间态）— 2026-12-14T13:23Z

此记录描述 2026-12-14T13:23Z 的历史中间态，不是当前 workflow 状态。Android workflow 当时包含 `gradle/actions/setup-gradle@8da46b539cd8fe6ab27ca75128919a18d757604c`。该 commit 的 `setup-gradle/action.yml` 声明 `cache-provider` 缺省为 `enhanced`，描述该模式使用商用的 `gradle-actions-caching`；同一文件提供 `basic` 模式并描述其使用基于 GitHub Actions cache 的开源实现。

当时的 workflow 已显式选择 `cache-provider: basic`，不再依赖 proprietary enhanced cache 的默认值。随后发现 basic 模式仍会保留该 action 作为 active workflow dependency，因此当前 workflow 已移除整个 action，改用固定 commit 的 `actions/setup-java` Gradle cache。最终状态与替代实现证据见[Gradle action 移除记录](gradle-action-cache-action-removal-2026-12-14.md)；该历史 inventory 已另存为[中间态快照](ci-supply-chain-reference-inventory-2026-12-14-pre-gradle-action-removal.json)。

## 固定 commit 证据

`gradle/actions` 根 LICENSE（SHA-256 `1630d48dbf619d1bbf9d5718cbc28a597a352117435aad6c2c55d7980852ce19`）声明仓库主要为 MIT，但明确说明包含另行许可的 proprietary `gradle-actions-caching` 组件。该组件的许可证文件 SHA-256 为 `f48d6af9f15d2e618e15f839296c10b59e40a21a75417367ca7d94762ec59cc0`；文本将用途限定为 internal CI/CD，并限制未经条款/许可的再分发。固定版本 `setup-gradle/action.yml` SHA-256 为 `fbea0569ff2b65ec378ba57313ff5538bb64c063ae3acc399caffb57063b08d0`。

完整 raw file URL、字节长度/hash、action 输入行号、当时 workflow 源 hash 和历史 inventory 报告 hash 均见[机器可读历史证据](gradle-action-cache-license-scope-2026-12-14.json)。这些是固定 ref 上的文件观察，不是签名 provenance 或法律意见。移除 action 使它不再属于当前 workflow 清单，但不判断此前运行该 action 的许可范围、action 下载包是否曾携带 proprietary 组件，也不批准其他依赖。production task 5.2 仍要求冻结候选的完整依赖审阅和非作者 reviewer，因此继续 pending。
