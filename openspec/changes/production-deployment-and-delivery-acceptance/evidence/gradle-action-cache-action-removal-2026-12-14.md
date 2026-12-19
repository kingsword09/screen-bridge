# Gradle setup action 移除与当前缓存实现

2026-12-14 Android workflow 已移除 `gradle/actions/setup-gradle`。此前的 `cache-provider: basic` 只关闭 enhanced cache 选择，不能证明 action 包内不存在单独许可的 proprietary cache 组件，因此最终选择从 workflow 删除该 action。旧 basic-mode 清单已保留为[历史快照](ci-supply-chain-reference-inventory-2026-12-14-pre-gradle-action-removal.json)，上游许可证调查也已标注为历史中间态，见[许可证范围记录](gradle-action-cache-license-scope-2026-12-14.md)。

Android workflow 现在用固定 commit `actions/setup-java@d1374f8ac74474200d16ef8ecee22c7ae7a51880` 的 `cache: gradle` 与显式 Gradle 文件/lockfile 列表。该 ref 的 `action.yml`（9,992 bytes，SHA-256 `438144b4f12c9816776d8a6157b3fdfe156ffe5eacb955dd7205b9dde16c5feb`）声明 `gradle` 与 `cache-dependency-path` 输入；`src/cache.ts`（15,853 bytes，SHA-256 `957ae97f43d3a54489e1406116c10f855b896231b34c224699257a4dbbf831b4`）导入 `@actions/cache`，并实现 Gradle 依赖与 wrapper cache 的恢复/保存。固定 ref 上 README 的 SHA-256 为 `89af4ab310a6b6f1b7ee8041ceef87013b68f336e6b7be109d148ead81108410`。这些哈希对应公开上游文件，不是签名 provenance 或许可批准。

当前 workflow SHA-256 为 `dee93a3f3a1337e2aecb7c02a1787e6d9077ae7ac6d1d16d4961a176f1087c2c`。重生成的 [CI action/镜像引用清单](ci-supply-chain-reference-inventory-2026-12-14.json) SHA-256 为 `3d8d9d3846e5b17ba1dbbe1320398b520af94640a0863cf1ebea9b724e761f60`，记录25次固定 action 引用、6个唯一 action 仓库/ref，以及4个固定 digest 的容器镜像；当前 Android workflow 不含 `gradle/actions/setup-gradle`。供应链清单检查拒绝该 action 的缺失、enhanced、external 和 basic 配置。

本轮检查结果：供应链工具8项、`tools` 全套168项、`deploy/connectivity` 全套53项通过；三个 workflow 的 `actionlint -ignore SC2046` 通过，当前清单 `--verify-report` 校验通过。这里没有运行 GitHub Actions CI，也没有把本地 fixture 当作上游 action 或外部 CI 行为验证。

移除 action 不判断此前运行该 action 的许可范围；action 下载包是否携带专有组件、历史使用条款及其他 CI/镜像/SDK 的组成与许可仍须独立审阅。当前供应链 inventory 也不是完整 SBOM。production task 5.2 与最终发布准备度 5.3 继续 pending。

机器可读摘要与所有源 SHA-256 见[JSON 证据](gradle-action-cache-action-removal-2026-12-14.json)。
