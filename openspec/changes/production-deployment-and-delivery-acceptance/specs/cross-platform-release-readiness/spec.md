# Spec Delta

## Purpose

定义 ScreenBridge 桌面与移动发布候选的完整性、身份兼容性和验收证据要求，使构建成功与可升级、可分发且经实际验证的发布状态彼此区分。

## ADDED Requirements

### Requirement: Release artifacts identify their version, platform, variant, and integrity evidence
每个准备分发的 ScreenBridge 发布产物 SHALL 与该平台声明版本和目标变体匹配，并提供可核验的 SHA-256 清单及签名/未签名状态；产物与校验或发布标签不匹配时 SHALL 阻止发布。

#### Scenario: Release candidate is assembled
- **WHEN** 平台流水线为 release tag 生成安装包或归档包
- **THEN** 发布资产 SHALL 报告平台、版本、变体、签名状态和 SHA-256，且 tag、应用元数据与文件名版本相符

#### Scenario: Artifact integrity or version check fails
- **WHEN** 产物哈希、版本元数据、平台变体或规定的签名检查不匹配
- **THEN** release SHALL 被阻止，并保留可定位失败项的流水线结果

### Requirement: Platform identity and upgrade behavior are verified before supported updates
ScreenBridge SHALL 在每个平台发布前验证既有安装身份和该平台的升级前置条件；平台不能自动升级或不能保留系统授权时，发布说明 SHALL 指明用户需要执行的动作。

#### Scenario: Existing installation is upgraded
- **WHEN** 操作员在受控测试设备上从当前受支持版本安装候选版本
- **THEN** 测试 SHALL 验证 application/bundle/service identity、用户配置和平台签名策略符合该平台既有升级路径

#### Scenario: Upgrade identity is unavailable or changes
- **WHEN** 候选包签名或安装身份与受支持更新路径不兼容
- **THEN** 该平台 SHALL NOT 被标记为原位升级受支持，且发布说明 SHALL 给出重新安装、配置迁移或权限重授的步骤

### Requirement: Release readiness distinguishes automation from device and network acceptance
发布记录 SHALL 将 CI 构建/单测、真实设备安装和媒体验收、真实网络/协议 endpoint 验收及安全审阅分别报告；未完成的必需项目 SHALL 保持未验证并阻止声称全矩阵交付完成。

#### Scenario: CI passes but required device or endpoint evidence is missing
- **WHEN** 自动构建通过而发布矩阵中的设备、网络、兼容协议或安全审阅项尚未取得证据
- **THEN** 发布状态 SHALL 列出未验证项，并 SHALL NOT 将 CI 通过描述为完整生产/跨平台验收通过

#### Scenario: Full release matrix is reviewed
- **WHEN** 责任人完成发布评审
- **THEN** 每个声明支持的平台/路径 SHALL 对应带版本与测试环境的通过证据，或明确列出不支持范围和发布限制
