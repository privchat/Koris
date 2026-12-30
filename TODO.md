# Neton 1.2.0 联调验收

- [x] RT-01 确定客户端与节点边界、版本、错误和读写语义，见 SPEC.md。
- [x] RT-02 msgtrans 独占客户端入口，鉴权、错误、限额、退出验证。
- [x] RT-03 KV、CAS、Watch 续读与压缩、租约续期及到期、重启持久性。
- [x] RT-04 Kotlin/Native 实连，Neton 服务发现与配置切换、错误回退。
- [x] RT-05 清理旧发行入口，保留来源说明，运行 Rust 工作区和 Neton 全量回归。

## 运行验证

- macOS ARM64。Neton 16 个 Native 模块与 KSP 共 1,144 项用例，0 失败，0 跳过。PostgreSQL 和 Redis 使用临时实例并通过报告检查。
- 连续三轮本地独立进程冷启动、正常退出、原目录重启。每轮均核对 KORIS_LIVE_OK 和 KORIS_RESTART_OK，检查监控路由的就绪顺序、存储关闭状态、授权读取与未授权拒绝。
- Neton 可选模块的 macOS ARM64、Linux x64/ARM64 ABI 已校验。Linux ARM64 执行、Windows 产物、跨机器加密访问与镜像构建未验，不能据此发布生产支持声明。
- Rust 全工作区使用 cargo test --workspace --locked --no-run 生成测试清单，分批执行 79 个测试程序，修复后按目标复测。最终 585 通过，0 失败，2 个默认忽略项为 quick_repair_child（由父用例拉起）和独立磁盘计时 two_phase_commit_cost。工作区文档测试通过。Watch 积压双轮 6,000 条写入验证耗时 756.54 秒，不能用作性能基线。
- 移除旧 gRPC 客户端入口、ctl、旧部署及其外部脚本。存储文件名保留，独立入口与镜像使用 koris。历史记录见 docs/upstream，原始许可与来源见 NOTICE。

- [x] RT-06 删除客户端 gRPC 和旧发行工具，验证 TLS、错误证书拒绝和鉴权。
- [x] RT-07 Linux x64 原生执行、非回环 TLS 和禁止远程关闭鉴权。[Neton 194c126d](https://github.com/netonframework/neton/actions/runs/51643671489) 与 [改名前的 68ba724](https://github.com/zoujiaqing/retcd/actions/runs/51643359160) 均通过。
- [x] RT-08 三节点选举、故障切换与恢复。

RT-06、08 已在 macOS ARM64 验证回环 TLS、错误 CA 拒绝、鉴权写入和同机三进程强杀主节点后重新选主、CAS 更新与原节点恢复。非回环由 Linux x64 CI 验收通过。上述 RT-05 数字为首次接入基线。

移除旧发行工具后，macOS ARM64 Rust 工作区 75 个测试程序共 570 项通过、0 失败、2 项默认忽略，文档测试通过。Neton 16 个 Native 模块和 KSP 共 1,144 项通过。

- [x] 统一产品、Rust crate、Native 适配器和互通用例命名为 Koris。

## Koris 会话与管理验收

- [x] K-01 会话租约与断线宽限。验证原进程认领、凭据轮换、过期拒绝、主动撤销及强杀主节点后旧实例过期和新主重新注册。跨节点认领不在本期范围内。
- [x] K-02 Watch 主动推送。完整回放保序，三次发布合并为一次刷新提示。容量为一的历史队列溢出明确返回错误 8，消费方须重读快照。
- [x] K-03 单连接复用。订阅积压时同一连接发布 192 KiB 配置，跨越租约 TTL 后注册仍可见。覆盖订阅取消和断线清理。该场景不代表极限带宽下的时延保证。
- [x] K-04 korisctl 与只读管理接口。实测 SPKI 错误拒绝、登录、状态、成员、键、租约及 TTL 查询、管理端口回环限制及未授权拒绝。

本轮 macOS ARM64 实连六项标记全部通过。Rust 76 个测试程序共 571 项通过、0 失败、2 项默认忽略，文档测试通过。Neton 16 个 Native 模块与 KSP 共 1,144 项通过，PostgreSQL 和 Redis 执行标记已核对。Linux 工作流须在开发仓库发布对应提交并更新固定版本后复验。

## 发布前计划

- [x] K-05 独立源码快照发布到 privchat/Koris，保留许可及来源说明。

## Koris 后续验收

- [x] K-06 可迁移会话的本地验收。强杀原主后两个客户端向新主并发认领，恰好一个成功，保留原租约 ID。另验 TLS 下错误令牌与命名空间拒绝、原令牌接管、撤销及旧凭据拒绝。仅支持同一集群有效令牌和剩余 TTL 内显式认领，普通会话语义不变。
- [x] K-07 首轮 macOS ARM64 Debug 长稳功能验收。单客户端 30 分钟 13,600 次写入与提示校验，8 客户端 15 分钟 42,400 次。前两轮使用迁移前的实验键前缀。改用 Koris 自有前缀后重跑三节点及 8 客户端 10 分钟，33,600 次通过。三轮均验证取消、旧凭据拒绝和撤销后摘除。
- [x] K-07 Linux x64 Release 两轮对照合计 137.6 万次写入。[历史窗口](https://github.com/privchat/koris-kotlin/actions/runs/51772249368)及[页缓存](https://github.com/privchat/koris-kotlin/actions/runs/51772466306)验证通过。仅写可复现 RSS 增长，历史保留、页缓存及分配器空闲页均有贡献。两轮静置后 FD 19、活跃 Watch 0。
- [x] K-07 启动监控资源回收。复现 EarlyServer 释放后重新绑定端口失败，[3f7a00c](https://github.com/privchat/Koris/commit/3f7a00c12ea1004c863d53018b9af87d6e2ee359) 增加安装路由前后端口复用回归。
- [x] K-07 Linux Memcheck 对比。仅写与 Watch 四种负载的 possibly lost 从 [2,180 B / 8 块](https://github.com/privchat/koris-kotlin/actions/runs/51776531007) 降为 [0](https://github.com/privchat/koris-kotlin/actions/runs/51777889152)，确定与间接丢失均为 0。
- [x] K-07 [Linux Release 51804468542](https://github.com/privchat/koris-kotlin/actions/runs/51804468542)（Koris 2845f07，SDK 881d710）共 147.2 万次写入，分两轮、各静置 90 秒。历史组每个负载 16 万次，Watch 第二次静置 RSS 不压缩 243.8 MiB，保留 1000 revision 为 54.4 MiB。缓存组每个负载 9.6 万次，压缩后默认 59.6 MiB，40 MiB 联合预算下 50.7 MiB。两次静置 FD 均为 19，活跃 Watch 均为 0。四组 Memcheck 丢失和错误均为 0。仍需按生产速率、键基数与离线窗口验证长期平台值。
- [x] K-07C 过期游标触发快照重订阅并读到下一次配置，连续 40 次提前结束订阅。[Linux Native 契约](https://github.com/privchat/koris-kotlin/actions/runs/51816320418)
- [x] K-07A 八轮矩阵完成。[对照 fcc4c0d](https://github.com/privchat/koris-kotlin/actions/runs/51815086038) 和 [修复 38e8883](https://github.com/privchat/koris-kotlin/actions/runs/51816320429) 共 332.8 万次写入，长期平台值待验。
- [x] K-07B 热键历史容量回归，65,536 个版本压至 16 后数组容量为 16。页缓存、WAL 单变量对照已完成。
- [x] K-07B 单节点刷盘时间戳无界增长已修复（736fc10）。六组各消除 6 MiB；[常规 Release](https://github.com/privchat/koris-kotlin/actions/runs/51841097562) 与 [分配栈诊断](https://github.com/privchat/koris-kotlin/actions/runs/51841097423)均通过。
- [x] K-07D 静置 Watch 清零，FD 19～20，独占实例无残留租约，旧会话过期，四类 Memcheck 通过。
- [x] P0-1 峰值与窗口联算、全局 Watch 准入及超额恢复，Linux ARM64 Release 9 组各 8 轮通过。
- [ ] K-07 实际部署容量仍待验。按部署的峰值 revision 速率和最长回放要求设置保留窗口，长周期复核压缩后堆、FD、Watch 与重同步次数。
- [x] 独立 koris-kotlin 已在本地完成拆分。移除 neton-koris，保留通用发现与配置接口。macOS ARM64 通过 SDK 依赖检查、TLS、三节点切主及应用支付验收。Linux x64 和 ARM64 编译通过。
- [x] SDK Linux 互通和应用支付验收通过。

- [x] K-07 Rust 三入口独立构建、显式关闭周期压缩、三项缓存联合预算。Linux Release 对照另记于 docs/benchmarks/k07.md。

## 跨语言客户端契约

- [x] 在 README 列出 Rust、Kotlin/Native 与 korisctl 的功能、TLS 要求、键路径示例和共享协议库。
- [x] P0 按二进制编码后的字节数，用 1 MiB − 1、等于、超过 1 MiB 的请求、响应和推送验证边界。Kotlin 补响应及推送解析前检查，统一错误码 8。
- [x] P0 日志默认不输出原始 Command、Reply、密码、token、恢复凭据和 KV 值。保留 Command 无 Debug 的限制，检查 Reply 派生 Debug 和嵌套 JSON 的暴露面。
- [x] P0-2 保留 Rust 原始字节 KV；使用同一组路径向量验证 Rust 与 Kotlin 双向读写、空值、缺失、非法路径与失败写入不重放。服务端私有租约标记不进入公共键构造器。
- [x] P1 核对 msgtrans TCP 的 CA 与多 pin 轮换能力。Kotlin 使用 CA，Rust 可显式选择 CA 或 pin。拒绝错误信任根、错误身份、错误 pin 与远程明文。Rust 高级 Watch 与租约管理按真实消费者需求评审。

## KP-01～10 二进制迁移

[跨仓契约](https://github.com/privchat/koris-protocol/blob/main/TODO.md) 取代客户端 JSON 线协议。原 v1 实测记录仅作对照。

- [x] KP-01～07 共用黄金向量、直接分派、会话认证、CLI 和双端 SDK 迁移。旧 JSON 客户端请求被拒绝。
- [x] KP-08、10 真实单节点及三节点恢复，跨语言读写、撤权、分页、缓存冲突与授权重置。
- [x] KP-09 [macOS Release 对照](docs/benchmarks/kp09.md)。保留写入波动与尾延迟异常。
- [x] Linux ARM64 Release 非回环 TLS 和三节点互通，21 组长稳与 4 组 Memcheck 通过。[逐轮数据](docs/benchmarks/kp09-linux-arm64.csv)。
- [x] Cargo.lock 固定 msgtrans、koris-protocol、koris-client，独立检出可构建。
- [x] KP-09 普通 Put 移交键值缓冲，WAL 复用小缓冲并限制大批次留存。完成两组 [256 B Release 交错对照](docs/benchmarks/kp-write.md)，撤回 Raft 调度实验。
- [x] KP-08 最终 macOS ARM64 Release 15 分钟 Watch 回归，4 客户端、31700 批，租约归零，静置后 19 FD。见 KP-09 记录。
- [x] 最终本地回归。Koris 工作区 575 通过、0 失败、2 项默认忽略。quick_repair_child 由父测试驱动，two_phase_commit_cost 单独运行 Release 通过。msgtrans 240、OpenRaft 192、koris-protocol 4、koris-client 5、Kotlin/Native 5 项均通过。跨语言脚本完成 12 个检查标记，包含表和向量校验。

- [x] KP-09 Linux ARM64 虚拟机逐请求诊断与独立刷盘对照，见[实测](docs/benchmarks/kp-write.md)。最慢 10 条中同步占 95.5%，两种系统调整均已撤销。
- [ ] KP-09 在独占 Linux 物理机和本地 NVMe SSD 上验证同步长尾，保留原有刷盘与一致性条件。虚拟机结果不作为物理机验收。

- [x] P0-1 / P0-2 [验收记录](docs/benchmarks/p01.md)，macOS 全量 578 通过、2 默认忽略。
- [x] macOS ARM64 实机单节点重启换证。回环与非回环各 9 阶段全部通过。Kotlin CA、Rust CA 和 Rust 多 SPKI pin 验证双信任、撤旧、撤旧前后回滚和最终收敛，复查 Watch、租约和配置。三节点故障切换另测通过。
- [x] Kotlin CA + SAN + 多 SPKI，错误 IP SAN（同一公钥）与错误 pin 独立拒绝。回环三节点逐台换证三轮，恢复时间和探针失败计数见 SPEC。
- [ ] 多主机环境持续并发业务流量及在途请求中断分布。复验慢节点、网络分区和移交超时下的恢复时间。

- [x] 计划停机。可选 SIGTERM 请求排空、Leader 主动移交、接任 ID 与持久化退出核验。三个模式各完成三轮三节点换证，见 SPEC。
- [ ] 将计划摘除与真实部署侧流量管理联调，验证长连接在途请求及多主机故障恢复。独占 Linux 物理机 NVMe 继续待验。

- [x] 复用 Status 和 msgtrans OneWay，覆盖计划通知、Kotlin 路由摘除、连接代次隔离、重复成员与跨集群拒绝。
- [x] 四协程连续读写、突然断连、确认结果逐键复查、暂停两名投票节点时的有界降级与恢复后读写。见 SPEC 实测记录。
- [ ] 复验跨主机部署、通知链路拥塞及 Watch 与租约独立恢复。SDK 不自动迁移已有会话或重放业务写入。

## Raft Peer 迁移与服务依赖清理

[RP-01～06 验收记录](docs/benchmarks/rp-peer.md) · 两轮工作区分别通过 582、584 项，均 0 失败、2 项默认忽略。最终依赖另验节点专项 43 项、跨 SDK 与 Linux 三节点。

- [x] RP-01  msgtrans TCP 支持证书链、私钥和强制客户证书验证。双向 TLS 校验 CA、目标名称及节点身份，拒绝错误身份、过期证书、无证书与明文降级。
- [x] RP-02  Peer Binary 1 使用独立操作表，Hello 核对协议、节点、集群。请求响应由 msgtrans 关联，保留有界 bincode 载荷。拒绝未知编号、错误方向、截断、超限与尾随数据。
- [x] RP-03  msgtrans 实现 OpenRaft 网络工厂、投票、日志追加、快照分块。按节点复用连接和超时预算，控制流量不能被快照饿死。
- [x] RP-04  Peer 服务及转发覆盖 ForwardWrite、ForwardRead、ForwardMembership、AuthSync、ConfirmLeader、LeaseTimeToLive、TransferLeader。保留授权、读屏障、角色变化和未知写结果，不自动重放。
- [x] RP-05  真实三节点验证选举、落后追赶、快照、慢节点、失去多数、认证、维护移交、地址变动、重启和恢复。
- [x] RP-06  删除旧 Raft gRPC 监听、拨号、桩和测试替身。禁止混用旧节点，统一停写、追平、备份、整组停机、升级、确认多数派再恢复业务。回退须整组执行且保留已提交日志。
[RP-07～11 验收记录](docs/benchmarks/rp-domain.md) · 构建、离线导入、真实客户端与服务调用分层验收。

- [x] RP-07  KV、Txn、Lease、Cluster、Auth、Lock、Election 和 Maintenance 逐组改用普通 Rust 类型，保留权限、默认值及错误码。
- [x] RP-08  按真实二进制尺寸分片 Watch，保留重同步、背压、错误与鉴权语义，解耦统计和 tonic。
- [x] RP-09  独立 etcd 原始快照导入工具，保留租约、权限、KV 和样本验证。
- [x] RP-10  以真实客户端与领域测试替代剩余 gRPC 测试夹具，保留行为覆盖。
- [x] RP-11  主工作区 normal、build、dev 依赖及锁文件清除 prost、tonic、pbjson、etcd-client 和代码生成器；无 protoc 构建。
- [x] RP-12  完整工作区及跨 SDK 回归，Linux Release 真实长稳。比较吞吐、尾延迟、复制滞后、RSS 与恢复；独占物理机 NVMe 另验。

[RP-07～11 本地验收](docs/benchmarks/rp-domain.md) 工作区 585 通过，Linux ARM64 Release 六组与三节点复验通过。

### RP-12 [Linux Release 与多集群验收](docs/benchmarks/rp12.md)

- [x] e5f94c5 与 d5a064f 两版同机 mTLS 三节点串行写 3 组 ABBA、滚动恢复、RSS 和采样 revision 差。候选版另测。
- [x] 复现并行中断。新增多数派确认一次重试、持续失联拒读、换主立即返回和真实三节点故障注入。工作区 588 通过、0 失败、2 默认忽略。
- [x] 三套独立集群两轮并发长稳，分别完成 321100、335800 批。九个节点每轮均收敛、Watch 归零。
- [x] [转发写队头阻塞与断连](docs/benchmarks/rp12-pressure.md) 已复现、修复并完成三集群注入对照。串行组 3/3 失败，受限并发组 3/3 通过。保持原有超时、持久化和多数派规则。早期截断日志无法逐条归因。
- [ ] 独占 Linux 物理机与 NVMe 性能验证继续待验。

- [x] 全候选版 Linux ARM64 Release 六组 K-07 均完成 8 周期和资源回收检查。
- [x] 转发修复后工作区 589 通过，OpenRaft 192 通过。Linux Release 三套集群 352700 批，六组单机 8 周期，联合退出码 0。3 次 AppendEntries 超时后复制恢复。

### P0 维护与故障恢复

- [x] P0-1 消费者构建基线对齐 827affb / 1191156 / d72a11a，移除 Kotlin CI 对 protobuf-compiler 的安装。Rust 在现有 reader 中处理通知，发现预算和终态拒写通过三节点测试。
- [x] P0-2 本地三节点计划停机与异常断连、显式租约认领和 Watch 补订、无多数派降级、Linux 独立网络命名空间延迟与分区恢复。详见 SPEC 的 P0 联调记录。
- [ ] 服务端 5606c99 锁定 Rust ca6240a、协议 e5677ed，Linux x64 已通过。真实多主机、生产流量管理、通知通道拥塞及独占物理机 NVMe 仍按上文待验。
- [x] 注入迟到 Status 响应和丢失维护通知，十轮回归确认失配响应不误摘除健康连接，丢通知时断连仍摘除。
- [x] Linux ARM64 Release 历史 6 组、缓存 9 组各 8 轮最终通过。实测及限制见 SPEC 的 P0 最终复验。
- [ ] 复现共享宿主高负载时多个独立实例同步超时或流关闭，关联宿主调度、VM 停顿、WAL 时延与客户端超时，区分资源饥饿与服务端问题。

### RP-13 共享宿主压力

- [x] 分离客户端调度停顿与 WAL 等待，限定同一会话的补探测，限制队列和非批处理在途任务，剔除尚未提交的失效业务变更。
- [x] Linux ARM64 三实例故障测试连续三轮通过，接入 peer-pressure。详见 docs/benchmarks/rp12-pressure.md。
- [ ] 生产环境关联宿主与虚拟机调度、I/O 压力和逐请求记录。历史失败缺少同刻证据，不能判定具体宿主诱因。真实多主机与独占物理机 NVMe 继续待验。
- [x] RP-13 修复版回归通过（Koris 590 通过、2 默认忽略，OpenRaft 192，协议 4，Rust SDK 7，跨 SDK 互通与故障恢复）。Linux Release 两组 15 场景完成 166.4 万次业务写入，详见 SPEC.md。

### 生产验收
- [x] RP-14 准入隔离、等待与拒绝指标、双端写错误分类。
- [x] RP-15 通知拥塞、Watch 与租约恢复。
- [x] K-07C 容量估算与长稳复核。
- [x] 本地复验见 SPEC。工作区 592 通过、2 默认忽略，OpenRaft 192，协议 4，Rust SDK 8，Native 契约、滚动换证、维护和分区通过。容量模型测试已加入 Linux 工作流，[Linux](https://github.com/privchat/Koris/actions/runs/52368487408) 与 [Native](https://github.com/privchat/koris-kotlin/actions/runs/52368497349) 已通过。
- [ ] 将实际键分布、连接/Watch/租约峰值、缓存配置和压缩滞后代入模型复核。真实部署流量管理、宿主资源关联、真实多主机和独占物理机 NVMe 保留待验。

### 部署与压力归因
- [x] RP-16 就绪探针摘除、TCP 转发、在途排空与 Leader 移交验收。
- [x] RP-17 逐写阶段、虚拟机与宿主采样关联，受控同步延迟复验。
- [ ] [隔离部署与压力复验](docs/benchmarks/rp17.md) 后仍需在实际负载均衡器测传播时间和长连接切换，采集生产宿主调度及设备数据。真实多主机、独占物理机 NVMe 保持待验。
- [x] RP-16/17 本地回归与 Linux Release 15 场景长稳通过，详见 SPEC.md。[Koris c2f1ee2](https://github.com/privchat/koris/actions/runs/52402273430) 的部署演练与诊断负例通过。Kotlin d5300f2 三处固定引用对应的 [Native](https://github.com/privchat/koris-kotlin/actions/runs/52402283709)、[K-07](https://github.com/privchat/koris-kotlin/actions/runs/52402283628)、[K-07B](https://github.com/privchat/koris-kotlin/actions/runs/52402283812) 全部通过。
- [x] maintenance_routes 定位到初始选主与首次写入竞态。测试前核验初始集群收敛，保留分阶段错误，四组并发 240 次通过，无写入重试。
- [x] [生产部署规程](docs/deployment/production.md) 和逐成员容量预检。加入多数派、摘除与停机、内存、磁盘、Watch 和 FD 边界，三种 CLI 退出码已复验。
- [ ] 用生产实测替换样例，复测单节点维护后的峰值和剩余资源。真实多主机与独占物理机 NVMe 保留待验。

### 备份与发布验收
- [x] 防止离线备份覆盖已有文件，拒绝在运行中覆盖数据库，暂存恢复并防止中断后误启动。
- [x] [灾备手册](docs/deployment/recovery.md) 与 macOS、Linux ARM64 本地 Release 演练。周期恢复、强杀后 WAL 补放、三成员分别恢复、版本不符拒绝。详情见 SPEC。
- [x] DR 基线 4e33f8a 恢复步骤已通过 Linux x64 CI。
- [ ] 正式发布前在候选提交复核产物、版本、校验清单和升级回退，记录实际数据量下的恢复点和服务恢复时间。
- [ ] 跨故障域备份、真实多主机演练、独占物理机 NVMe 继续待验。
- [x] DR-01 在目标独占期间检查 WAL 与持久化进度，强杀后直接覆盖及 --force 均拒绝，核对 WAL 摘要和重启读回。
- [x] DR-02 七阶段进程退出注入、标记保护、独立目录恢复、残尾拒绝，接入 Linux 工作流。
- [x] Rust 公开索引与安装已复验。

### REL 本地发布演练
- [x] REL-01 更新撤回的 pin-project-lite、validit、serde 系列锁定版本。
- [x] REL-02 msgtrans 2.1.0 本地候选，Rust 与 FFI 全量测试、独立打包。
- [x] REL-03 切换官方 OpenRaft 0.10.2，删除内置源码和自有发行包。
- [x] REL-04 联合打包 protocol、client、domain、storage、raft、migrate、koris、msgtrans。
- [x] REL-05 Kotlin 本地 Maven 签名和独立消费。详见 SDK SPEC。
- [ ] 真实多主机与独占物理机 NVMe 待验。Kotlin 未上传。
- [x] REL-06 已推送 DR 基线六个工作流成功，本地候选全量回归与 Release 灾备通过。详见 SPEC 的 REL-06 验收记录。后续候选推送后需独立复验 CI。

### 0.1.0 与上游
- [x] 统一七个自有 Rust 包与 Kotlin SDK 的默认版本，分开产品标识和 Raft 日志能力。
- [x] OpenRaft 0.10.2 隔离迁移验证，覆盖单选民刷盘、慢盘追赶、指定 Leader 移交及故障回退。只对可复现的上游差异提 PR。
- [ ] 真实多主机与独占物理机 NVMe 待验。Kotlin 未上传。
- [x] REL 基线 7 个工作流成功。本地 0.1.0 回归、联合打包、签名及恢复通过，详见 SPEC 版本统一验收记录。

### REL-07 官方 OpenRaft 迁移

- [x] 0.1.0 两仓推送、SDK 固定服务端提交及四个工作流验收。链接见 SPEC。
- [x] 删除自有共识包和根路径依赖，锁定官方 0.10.2，更新 CI 和本地联合打包。
- [x] KRP v2 握手、WAL 持久化门槛、成员备份、线性化读、首次多数派确认、Leader 移交、慢盘及快照重传验收。
- [x] 旧版写入新版恢复、同版单节点和三成员演练、跨 SDK 及故障恢复。
- [x] [服务端 ff95149](https://github.com/privchat/Koris/actions/runs/52617040176) 迁移 CI 通过。当前本地 P0 变更需另验。
- [ ] 真实多主机故障演练、独占物理机 NVMe 尾延迟继续待验。
- [x] 本地 Linux ARM64 Release 长稳 history 6 组、cache 9 组、每组 8 轮；两轮构建差异、堆和 RSS 见 SPEC。
- [x] 迁移后工作区 603 通过、0 失败、2 默认忽略，Release 磁盘测试单跑通过，Raft 111 项通过。

### P0 发布准备（0.1.0，本地）

- [x] P0-01 msgtrans 2.1.0 候选 bc3f58e 库在 Rust 1.88 编译，稳定版工具链 243 项测试、单包发布 dry-run 及 2.0.0 双向互通通过。
- [x] P0-02 八包联合打包、规范化清单及摘要检查，解包后隔离构建 Release。官方 OpenRaft 0.10.2，服务依赖树无旧 RPC 栈。
- [x] P0-03 Rust 客户端替换两处高版本 API，1.88.0 联合候选全目标及最小库、仅客户端、仅服务端编译通过。三仓增加 MSRV 作业。
- [x] P0-03 上轮固定 protocol 2f1d4a1、client 06b8d7e、msgtrans bc3f58e，同步 Cargo.lock。使用本机 Git 对象缓存，原工作区和独立源码目录都通过 1.88.0 离线锁定检查。
- [x] 远端复验。冻结基线四仓 9 个工作流、18 个作业通过，覆盖迁移后的固定引用。
- [x] P0-04 Rust 正式发布与公开解析已完成，见文末。
- [ ] P0-05 Maven 本地签名、独立验签与三端消费通过。已确认 com.netonstream 可访问且公钥可发现，公开发布与下载待验。
- [x] P0-06 本机三进程停写升级、强停新版 Leader、损坏副本拒绝、旧程序从完整冷备恢复、继续写读通过。禁止跨代混跑或新写入后直接回退。
- [ ] 真实多主机与独占物理机 NVMe 继续待验。Kotlin 未上传。
- [x] P0 联合回归 614 通过、0 失败。4 个默认忽略项均由专项或父测试覆盖。八包摘要、离线重建与 KRP 故障回退通过。

## DR-03 崩溃后离线恢复与发布基线

- [x] Linux Debug 重现原任期重复竞选，补齐 WAL 投票镜像同步修复、损坏独立镜像拒绝与启动首个 panic 诊断。覆盖检查点前 SIGKILL、完整对读和恢复后写入。
- [x] Linux CI 增加 40 轮真实进程强杀和延迟同步，保留原工作区全量测试与 DR-01、DR-02。
- [x] msgtrans f4d1674、koris-client 7f9b834、koris-protocol 2f1d4a1 固定到清单和锁文件。Kotlin 坐标 com.netonstream:koris-kotlin:0.1.0。
- [ ] 真实多主机与独占物理机 NVMe 待验。Kotlin 未上传。
- [x] DR-03 本地验收。Linux ARM64 Debug 最终用例 60/60，Release 延迟注入 100/100。macOS 工作区 605 通过、2 个原有忽略项。Rust 1.88 全目标、8 个 crate 摘要及独立构建、三节点恢复与 KRP 冷回退、跨 SDK 和支付验收通过。仅限隔离测试环境。

## 0.1.0 发布候选冻结（2026-12-30）

- [x] RC-01 七仓同步并锁定[源码基线](SPEC.md)，不发正式标签。上一轮四仓 CI 18/18 通过。
- [x] RC-02 八份本地归档摘要复核，四个独立包单包预演通过，见[依赖与顺序](docs/deployment/dependencies.md)。
- [x] RC-03 Kotlin 四坐标和 25 个依赖 POM 核对完成，三端离线消费通过，公开密钥验签 22/22。
- [x] P0-04 Rust 正式发布与公开解析已完成，见文末。
- [ ] P0-05 Central 已验证 com.netonstream。复核组织配额，获授权后发布四坐标并从 Central 独立消费。
- [ ] 跨故障域备份、真实多主机与独占物理机 NVMe 继续待验。

## Rust 0.1.0 发布验收

- [x] 公开下载 8 个包，提交、SHA-256、所有者和独立编译通过。隔离目录安装 koris、korisctl、koris-migrate，均为 0.1.0。
- [x] 正式服务端三进程恢复 1512 ms，冷回退 783 ms，离线备份未丢已确认写入。定期快照落后一个修订。
- [ ] Kotlin 发布、真实多主机和独占物理机 NVMe 继续待验。
