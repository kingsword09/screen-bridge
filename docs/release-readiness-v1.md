# 发布准备度记录 v1

本规范用于填写 ScreenBridge 发布候选的验收记录。当前快照见 [2026-12-14 发布准备度](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-14.md)；原验收要求见 [production deployment tasks](../openspec/changes/production-deployment-and-delivery-acceptance/tasks.md) 和 [跨平台发布规格](../openspec/changes/production-deployment-and-delivery-acceptance/specs/cross-platform-release-readiness/spec.md)。

报告是验收证据索引，不是自动放行结果。发布负责人仍须逐项审核所声明支持的平台、设备、协议、网络与升级范围。

## 状态与证据范围

| 状态 | 含义 | 使用要求 |
|---|---|---|
| pass | 指定版本、环境和范围内的验收条件有直接证据 | 同行写明范围、命令或实验、日期和证据位置；不得扩大到未测试的环境 |
| partial | 同一要求已有部分证据，仍缺其他条件 | 列出已证明部分与仍缺门槛；不能用于声明该要求完成 |
| pending | 必需测试尚待执行或结果尚待审阅 | 写出所需环境与下一项实验；不能计为通过 |
| not_checked | 本检查没有观察该项，或该层级不在本次执行范围 | 明确是哪项工具、产物或实验未检查；不能把下层成功提升为该项成功 |
| skipped | 已尝试执行，但工具在产生有效结果前按明确条件跳过 | 保留原因，不复用旧运行的数据填补本次报告 |
| fail | 已执行且违反该项验收条件 | 记录脱敏原因和修复/复测要求；未修复前不得发布对应支持声明 |

整体结论只有在所有必需项均有对应通过证据，或经产品范围明确决定且公开说明不支持时，才可标记发布就绪。尚待硬件、签名、生产环境或独立审阅的范围不能因暂时不可用而从路线图删除。任务复选框比例不表示产品完成百分比。

## 候选版本与产物

每份记录至少包含以下信息：

- 日期、源码 commit/tag、工作树是否有未提交变更，以及 CI run 的实际 head SHA。不能把历史 CI 结果挂到当前未提交代码上。
- 平台、变体、目标架构、应用版本/build、产物文件名、字节数与 SHA-256。Android controller/agent、iOS App/Extension、macOS app/pkg、Windows EXE/installer 分开描述身份和签名事实。
- 签名类型和实际身份验证。Debug 签名、Mac linker/ad-hoc 签名和 unsigned IPA 均须按事实记录；安装器已签名不能推断应用 EXE 已签名。源码 entitlements 一致不证明实际 provisioning profile 具有这些能力。
- 产物清单工具及发布阻断结果，关联实际 workflow/run。fixture 通过只验证工具逻辑，不证明某次 release tag 已生成并发布全部产物。

工作树开发快照可以先建档，但须显式保留“候选未冻结”。其本地哈希只标识观察时的文件，不是已发布资产或当前源码所有文件的完整性证明。正式候选冻结后重新构建、生成 manifest 并核对本记录。

## 各类验收必须分别记录

| 层级 | 必需证据 | 不足以替代的证据 |
|---|---|---|
| CI 与本地构建 | 平台 runner、工具链、目标架构、run/commit、编译/测试/打包结果 | 另一平台交叉 check、历史 commit 的绿色 CI |
| 产物身份与完整性 | 实际安装包元数据、SHA-256、签名/未签名状态、应用/服务身份 | 源码配置、fixture 或可执行文件存在 |
| 真实设备与媒体 | 型号、OS/edition、显示模式、协商参数、网络、持续时长、实际接收/显示及测量方法 | Simulator、同机 loopback、enqueue/ready 计数或未注明含义的平均值 |
| 真实公网与兼容 endpoint | 操作员部署、外部网络、TLS/DNS、实际 ICE path/PAKE，或 RDP/Apple 的真实认证/画面/输入/安全模式 | health、端口可达、本地 STUN、合成 SDP、协议单测 |
| 安装与升级 | 从上一受支持版本到候选包的受控设备实验，配置/列表/权限/签名、卸载或回滚结果 | application ID 不变、重复安装 Debug 包或构建成功 |
| 运维恢复与轮换 | 对真实测试/预生产部署执行重启、证书/密钥切换、过期/回滚和新会话验证 | disposable Compose 或 TLS stub 的结果；它们可单独作为本地工具证据 |
| 独立安全审阅 | 非实现作者的审阅范围、锁定版本、发现/严重度、修复或接受决定 | 内部多 agent review、单元测试或只整理好资料包 |

延迟报告必须说明起点、终点、时钟校准和样本来源。未知项用 unmeasured；不能把编码输出时间标为采集时间，也不能把显示层提交或 ready 当作物理屏幕呈现。区间均值的平均值不能标为整场逐帧 p50/p95。

## 更新与放行

1. 锁定候选 commit/tag、支持范围和产物，重新核对各行证据是否覆盖同一版本；需要外部环境的行保持 pending。
2. 对实际产物运行 manifest/身份检查，并完成各平台设备安装、升级、媒体和网络矩阵。保留测试拓扑与准确能力限制。
3. 将运维恢复、密钥/证书轮换和独立安全审阅结果分别附入记录；修复导致对应组件改变时复测受影响范围。
4. 发布负责人逐行给出处置结果。未完成必需项保持未就绪，不以“报告已生成”完成最终矩阵任务。

报告和证据不得包含真实密码、邀请代码、TLS 私钥、TURN secret、账户、序列号、私人地址、屏幕帧或未脱敏日志。允许记录公开应用标识、构建 ID、产物哈希及需要核验的签名指纹。
