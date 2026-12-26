# Koris Binary 1 · 分布式协调与配置服务

Koris 是独立服务。继承 fastetcd 的 OpenRaft、MVCC、持久化、租约和内部节点通信。保留原存储格式与版权。客户端入口只用 msgtrans 2 的 TCP 双向 Request/Response 与 OneWay 推送，内部调用同一组已鉴权的服务方法，禁止回环代理、旁路写存储或双写。明文仅允许回环，远程要求 TLS 和已启用的鉴权，不得静默降级。

## 协议

客户端使用 [Koris Binary 1](https://github.com/privchat/koris-protocol/blob/main/SPEC.md)。msgtrans 管理关联 ID、方向、超时、压缩及分帧。biz_type 是操作码。首帧 Hello 选择协议版本和能力。Bind 校验并绑定连接凭据，断线后重新绑定。认证交换使用 Authenticate。所有业务请求复用原权限检查，Watch 转发前复核。写超时结果未知，不得自动重放。

- kv.range、kv.put、kv.deleterange、kv.txn、kv.compaction 共享 MVCC 修订号。默认线性读，事务比较失败返回 succeeded=false。
- lease.grant、lease.keepalive、lease.timetolive、lease.revoke、lease.leases 使用真实租约 ID。断连不撤销，心跳不续租，过期由集群裁定。
- watch 从 start_revision（含）等待一个完整变更批次，空闲超时可用同一游标继续。快照 R 后请求 R+1，仅处理完整批次后推进。压缩或溢出要求重新读取快照，禁止跳过事件。旧式阻塞等待需另开连接。

## Neton

独立 koris-kotlin 通过 msgtrans-kotlin 连接，不把协议依赖放进 core。按环境隔离键前缀，实例使用租约键。配置在同一事务中创建不可变版本并切换 current。Neton 应用侧复用 ExternalConfigSource、ConfigRef 和 ServiceAddressSource。控制面故障须与权威空集合区分，坏配置保留最后有效版本。业务不依赖 koris revision 或传输类型。

## 二进制字段与上限

示例：KvPut 的 biz_type 为 0x11，向 demo/key 写入 value（不绑定租约）的 20 字节载荷如下。

    00 00 08 64 65 6d 6f 2f 6b 65 79 00 00 00 05 76 61 6c 75 65

认证凭据不出现在业务帧和诊断日志中。业务请求及最终响应各限 1 MiB，按编码后字节数计算。连接最多 128，收发保留缓冲各限 2 MiB。请求处理时限 4 秒，Native 端请求上限 6 秒。忽略 OneWay，不派发写操作。

| code | 处理方式 |
| --- | --- |
| 3 | 请求无效。沿用现有身份检查，启用鉴权后缺少身份也属于此类 |
| 4 | 等待超时。Watch 用原游标继续，写操作需先核实结果 |
| 7 / 16 | 权限不足 / 令牌无效 |
| 8 | 超限。缩小查询范围，写操作不得推断未提交 |
| 12 | 未支持的版本或操作 |
| 13 / 14 | 响应异常 / 正在排空 |

管理命令来自显式白名单。支持 auth.authenticate、auth.enable、auth.disable、auth.status、auth.user.*、auth.role.*、cluster.member.*、maintenance 的一元操作，具体集合见 crates/server/src/server/wire.rs。权限检查复用现有服务。内部节点管理与快照流不向 v1 客户端开放。独立监控端口提供 /livez、/readyz 和 /metrics。监控线程对完整路由持弱引用，避免延长存储生命周期。

### Watch 与配置

一次请求只接收一个 create_request。禁止 fragment 和 progress_notify。跳过 created 确认，返回首个事件批次或 canceled。压缩后读取权威快照，重新以快照版本加一订阅。Neton 的 changes 仅发送刷新提示，每轮重读 current 所在快照，并从 R+1 等待。提示允许合并，不能当作可靠事件消费。新客户端使用下文 K-02 的主动订阅。

配置键为 /koris/v1/data/{namespace}/config/{service}/current 和 releases/{id}（同级）。一次 txn 校验 current 值和新 ID 不存在，同时写入完整 JSON 文件组和新指针。首次发布比较 current 的 version=0。回滚生成新 ID。服务键为 /koris/v1/data/{namespace}/services/{service}/{instance}，值为 IP 字面量，服务端口由调用端统一配置。前缀只做命名隔离，权限隔离要求单独配置 RBAC。注册附带租约，withRegistration 每约 TTL/3 续期，续期失败取消工作，退出尝试撤销。网络故障时最终以租约过期为准。

### 就绪与停机

koris 启动先开放独立的监控端口，/readyz 保持未就绪。msgtrans 完成本地 TCP 会话接入后才安装完整健康路由，再由现有 Raft 就绪条件裁定。10 秒内无法确认接入则停止启动。SIGTERM 先排空 msgtrans 并释放分发入口，再停 Raft 并同步 MVCC。监控线程不得持有超出服务生命周期的数据库强引用。通过同目录重启和检查日志同时验证数据与关闭状态。

## RT-06～08 独立接入

删除旧客户端 gRPC 入口和健康服务，监控仅在独立端口。OpenRaft 内部 peer 暂保留 tonic。非回环监听要求 msgtrans tcp-tls 完整 PEM 证书链、私钥和已启用的鉴权。Native 客户端用指定信任根校验 DNS 或 IP，失败禁止回退明文。非回环禁止关闭鉴权。三节点使用独立进程、端口、持久化目录和同一初始成员表，验证提交、主节点终止、重选与恢复追平。Linux CI 构建服务端并运行相同 Kotlin/Native 契约，区分主机执行与交叉编译。

## 名称与兼容边界

Koris 由 koris、koris-raft、koris-storage、koris-proto 和 koris-migrate 组成。Rust 端维护本协议和行为，独立 koris-kotlin 在 CI 中固定完整服务端提交。切换客户端协议不改变持久化格式及节点间 RPC。客户端与服务端必须一起升级，不保留旧 JSON 回退。

## K-01～04 · v1 增量契约

- K-01 每连接最多一个可选会话租约。session.grant(grace_seconds=3..120) 返回 ID、TTL 和仅交给持有人的 resume 随机凭据。服务端每 TTL/3 使用 msgtrans 反向请求（biz_type 0x42，空请求回复两个零字节），成功后走原租约续期路径。断线停止探测，尽力最后续期一次，以集群 TTL 到期为准。session.resume(ID,resume) 只允许原接入进程、相同鉴权令牌和未过期的离线记录，成功轮换凭据。进程重启、失去凭据、无法续期均需按注册状态重新建立。普通 lease.grant 不变。
- K-02 watch.subscribe(id,key,start_revision,coalesce_ms) 订阅单个二进制键。id 为连接内唯一正整数，起点为正整数，最多 16 项。biz_type 0x22 单向消息附带 id。窗口 0 逐批传递原始结果，1..1000 ms 合并为刷新提示，提示不代表完整历史。压缩、取消、溢出需按快照重同步。watch.cancel(id) 和断线释放资源。
- K-03 在一个连接上复用请求、推送和探测。订阅任务独立于请求处理，发送限时，慢消费者不能无限积压。配置读取采用快照 R 后从 R+1 订阅。旧 watch 保留一次等待语义。
- K-04 korisctl 复用 msgtrans 请求和现有 ACL。管理端口默认关闭，仅支持显式回环地址和已启用的鉴权，传入 root 的 Bearer 令牌，限定为只读诊断操作，不公开内部路由。

### 连接与恢复

客户端先建立接收通道再发送订阅，防止历史回放早于应答。以连接和 id 匹配推送，连接销毁时终止未完成的订阅。合并提示仅有订阅 ID、类型和批次数，客户端重新读取权威快照。推送前重新检查键权限，超出 1 MiB 返回错误 8，发送超时 2 秒关闭连接。取消不撤回在途消息，客户端应使用新 id。

会话探测间隔为 TTL 的三分之一。认领凭据不得进入日志，离线表最多 1024 项。重复绑定返回 6，凭据失效返回 9。认领只恢复续期，订阅须重新建立。显式 revoke 可提前结束租约。控制面不可用时最后一次续期可能失败，宽限期不保证足额。绑定仅管理续期，普通租约 ACL 仍然适用，不能用作业务写入的排他锁。

korisctl 使用 status、members、leases、ttl ID、get KEY 和 login USER。远程连接必须选择 --pin 或 --ca 配合 --server-name。独立 --admin-addr 只开放 GET /v1/status、/v1/members、/v1/leases，禁止透传任意操作。详细用法见 README.md。

## K-06 可迁移会话与 K-07 稳定性

显式 session.portable.grant 和 session.portable.resume 由同一个 namespace、令牌和租约 ID 关联。持有有效凭据即允许主动移交，不要求旧节点在线确认断线。绑定键 /koris/v1/sessions/{namespace}/{ID} 由原租约托管，保存凭据摘要。认领在单次 kv.txn 中比较旧摘要与租约并轮换摘要。并发只允许一次成功，失败不撤销租约，旧连接下次探测发现代际变化后停止。普通 session.grant 不增加 KV 读写。迁移不恢复订阅，不保证业务互斥。仅可信注册者拥有该前缀读写权，业务消费者不应有写权限。

长稳验收覆盖连续写、订阅、取消、认领和回收，记录实际运行时长、RSS、成功次数及异常数。区分本机验证与生产容量。

### K-06 线协议与失效边界

- 可迁移会话使用 0x43 和 0x44。grant 的 body 提供 namespace 和 grace_seconds（3 至 120）。resume 另带字符串 ID 和上一代 resume。成功响应沿用 ID、TTL、resume。老服务端不认识新操作时直接失败，不回退为本机会话。
- 绑定键内容为带域分隔的 SHA-256 摘要，输入包含键名、ID、TTL、令牌和随机凭据。令牌与凭据明文不写入这个键。首次写入比较 VERSION=0，认领比较 VALUE 与 LEASE，原子替换后才续期。撤销或租约过期时由 KV 层连同服务键一起清理。凭据或代际不匹配返回 9。
- 接管只转移续期责任。旧会话下次探测读取权威绑定键，摘要不符则停止，旧连接未完成的续期可能再延长一次 TTL。不要从旧端撤销已移交的租约。普通 KV、显式续期与撤销仍按原 ACL 授权。该模型要求同一命名空间的注册者互信。声明失败或回复丢失时核对键与 TTL，禁止无条件重放。
- 新主必须在剩余 TTL 内可用且认可原令牌。令牌过期、跨集群恢复、失去内存句柄时按实例状态重新注册。能力只覆盖单个租约，不提供自动选主寻址或跨故障的业务锁。

### K-07 Linux Release 内存判定

在同一版 Koris、相同 Tokio worker 数和隔离的单节点数据目录下，用同样的 8 个固定键做两段等量写入。每段结束后关闭客户端并静置 90 秒，最后一次静置后才允许在诊断构建中调用一次 `malloc_trim(0)`。常规服务不主动 trim。对照组需分别检查空闲、仅写、会话认领、Watch 反复订阅取消、MVCC 压缩以及 redb 页缓存预算。会话元数据写入另计，以业务写入量对齐，不要求总 revision 相等。

- 采集 `/proc/PID/status` 的 VmRSS、RssAnon、RssFile、Threads，FD 数及服务端 revision、压缩水位、活跃 Watch。索引、最新值和 WAL 缓存指标是估算值，不能相加当成进程总量。
- glibc 的 `mallinfo2` 分别记录 arena 使用、独立映射和空闲块。线程缓存可能计入使用量。trim 前后 RSS 差反映可归还驻留页，不等同泄漏量。
- 用第二次静置减第一次静置比较残留增长。固定历史窗口下仍有增长时，先对照页缓存预算与分配器，再检查业务对象。未压缩的历史增长不能直接认定为泄漏。退出时 Memcheck 检查丢失分配，不能排除长期仍可达的无界集合。
- 任一客户端写入数不符、会话断言失败、观察不到预期压缩、异常退出或监测中断，均不能作为通过证据。此压测含主动延时，不作为吞吐或生产容量承诺。

实验与归因见 [K-07 内存验证](docs/benchmarks/k07.md)。默认配置不启用按 revision 自动压缩，指定 expected-nodes 等策略时需核对实际保留窗口。压缩是数据保留策略，禁止仅因 RSS 高就自动删除历史。

### 监控监听器所有权

启动探针与进度采样使用独立线程。EarlyServer 负责该线程的生存期。即使启动未安装完整路由或主运行时被阻塞，释放所有者也必须能够取消采样和监听、等待独立线程结束、释放监听端口。单次进程启动时的固定残留与持续写入时的 RSS 增长应分开验收。

[修复后 Linux Memcheck](https://github.com/privchat/koris-kotlin/actions/runs/51777889152) 检查了仅写 200 次和 Watch 200、600、2,000 次的独立进程。确定、间接、可能丢失的分配均为 0。该结果验证监控线程退出路径。长稳曲线来自修复前的 ec2fe54，生产容量仍需按部署负载验收。

## Rust 模块与 K-07 资源策略

Cargo 包、库、服务二进制统一为 `koris`。默认启用 server 和 client，可分别关闭。
`koris::protocol` 定义操作编号、字段编号、编解码、错误分类和 1 MiB 限额。SDK 内部的兼容对象不决定字节布局。
`koris::client::Client` 复用连接，供 korisctl 和真实进程测试调用。远端须选择 SPKI pin 或 CA 和目标名称。
`koris::server` 独占 Raft、存储及内部 protobuf。CI 单独编译三种组合，检查客户端依赖树。

周期压缩只由 leader 提议。省略 retention 且 expected-nodes 为正时保留 max(10000, 100 × 节点数) 个 revision，否则默认关闭。显式 0 关闭周期压缩，正值直接指定窗口。默认每 15 秒检查，间隔必须为正。停机时取消并等待该任务。磁盘紧急回收独立生效。部署窗口按峰值 revision/s × 最大离线秒数留余量，越过压缩水位必须重拉快照。
默认页、值、WAL 缓存分别取可用内存约 15%、5%、5%，上限 256、128、64 MiB，无法检测时取上限。可分别覆盖或独占使用 --cache-budget-bytes（至少 1 MiB，按 3:1:1 分配，余数归页缓存，值缓存按 16 分片向下取整）。预算不包含索引、历史、连接和分配器，不能据此推断 RSS 硬上限。

[Linux Release 51804468542](https://github.com/privchat/koris-kotlin/actions/runs/51804468542)（Koris 2845f07，SDK 881d710）共 147.2 万次写入，分两轮、各静置 90 秒。历史组每个负载 16 万次，Watch 第二次静置 RSS 不压缩 243.8 MiB，保留 1000 revision 为 54.4 MiB。缓存组每个负载 9.6 万次，压缩后默认 59.6 MiB，40 MiB 联合预算下 50.7 MiB。两次静置 FD 均为 19，活跃 Watch 均为 0。四组 Memcheck 丢失和错误均为 0。仍需按生产速率、键基数与离线窗口验证长期平台值。

## K-07A～D 复验契约

Rust 模块直接导出独立仓库 koris-client 和 koris-protocol，固定 Git 提交。客户端仅依赖协议与通信相关库，服务端私有复制格式不进入客户端。用真实进程区分缺失、空字节串、二进制和重复删除。
每组固定键空间跑八轮，不重启服务端，每轮静置 60 秒后采样。区分逻辑历史、页缓存、WAL、分配器保留，最后才执行诊断 trim。每轮检查写入、压缩进度、FD、Watch 与租约回收。过期游标必须重取快照并接收后续变更。详见独立 SDK 的 tools/k07.py。

[对照 fcc4c0d](https://github.com/privchat/koris-kotlin/actions/runs/51815086038) 和 [修复 38e8883](https://github.com/privchat/koris-kotlin/actions/runs/51816320429) 各跑 8 轮 Linux Release，每版历史组 80 万次、缓存组 86.4 万次写入。两版 240 次静置检查均为 0 活跃 Watch，FD 19～20。短程 Memcheck 各四组未报丢失。修复版 16 万次 Watch 写入后，关闭周期压缩与保留 1000 revision 的静置 RSS 分别为 281.0 和 51.4 MiB。该差异来自同版不同策略。容量用例证明单热键压缩后只保留 16 个槽位。压缩组跨轮堆增长仍待归因，不能据此保证生产内存上限。

## K-07B 周期归因

同一实例的 /metrics 暴露三个低基数 gauge。koris_raft_snapshot_index 是已完成快照覆盖的最后日志索引，koris_raft_purged_index 是 OpenRaft 逻辑清理水位，koris_wal_synced_purge_index 只在本进程 purge 标记同步成功后推进，重启归零。标记落盘并不保证已删除所有文件，需同时观察段数。日志索引和 MVCC revision 分属不同空间，按同一时刻采样，禁止直接相减。清理内存日志时同步刷新 WAL 缓存字节。

[736fc10](https://github.com/privchat/Koris/commit/736fc10) 修复单节点 LeaderFlush 已完成时间戳随提交次数增长的问题。单节点不发送 Replicate，追加日志时也必须按完成序号回收，保留未刷盘项，队列上限 16。[常规 Release](https://github.com/privchat/koris-kotlin/actions/runs/51841097562) 与 [分配栈诊断](https://github.com/privchat/koris-kotlin/actions/runs/51841097423) 均通过。六组末轮 OpenRaft 大块存活分配均从 6814 降至 670 KiB。保留 1000 revision 的 Watch 组末轮 glibc 在用堆从 13217 降至 7314 KiB，RSS 从 47760 变为 50620 KiB。已验证队列有界，未承诺进程 RSS 上限。 [数据与复验](docs/benchmarks/k07b.md)

## Rust 客户端能力与分阶段交付

> 面向独立仓库 `koris-client`。KP 系列采用 Koris Binary 1。P1、P2 的完整目录治理、分批灰度及业务验收仍属于后续规划。

[Rust 客户端](https://github.com/privchat/koris-client/blob/main/src/lib.rs) 支持连接复用、双向探测、推送订阅、固定版本读取、持久快照、配置监听和命名空间注册。低级订阅发生中断后调用方必须重建快照，高级 ConfigWatcher 负责重连与重读。

### P0 连接、订阅和配置读取

| 建议接口 | 最小行为 |
|---|---|
| `ConnectOptions / TlsPolicy` | 兼容现有 SpkiPin，新增 CaBundle 验证信任链及目标主机名。由部署者明确选择信任方式，校验失败不得改用另一方式或明文。明文仅限显式本机回环 |
| `RevisionSnapshot / read_snapshot` | 返回同一范围同一修订 R 的完整内容与来源标识。区分缺键、空值和读取失败。多页读取固定 R，遇压缩或无法保证一致时整次重读 |
| `WatchSubscription / subscribe / cancel` | 复用 K-02 单键订阅，支持逐批事件、合并刷新提示及显式重新同步通知。取消或关闭后不再向调用方分发迟到事件 |
| `SnapshotCache / load / store` | 按数据范围隔离、持久保存最近验证成功的完整版本，报告损坏、回退与持久化失败 |
| `ConfigWatcher / current / subscribe / shutdown` | 启动时可读本地快照，后台获取远端版本。返回不可变内容、来源、revision、最后同步时间及新鲜度；关闭时回收订阅和任务 |

**订阅循环**。先建立接收通道，再发起从 R+1 开始的订阅。以连接代次和订阅 ID 匹配消息，遵守每连接 16 项、单帧 1 MiB 及 K-02 窗口限制。窗口 0 保留完整事件批次，仅在消费成功后推进游标。合并窗口 1–1000 ms 的 hint 只通知重读，不能当作完整事件或推进依据。配置监听活动指针单键，从同一版本读取完整发布内容。不得假定支持前缀推送。

**恢复循环**。断线、压缩、溢出、订阅异常取消或无法连续处理时，标记需重同步，重新读取完整快照并从新 R+1 订阅。读取期间发生的新变更须经回放覆盖。旧代次的异步结果不得覆盖新状态。所有队列和重试有界，退避带抖动，允许显式停止。鉴权失效须上报并等待有效授权，禁止从磁盘缓存绕过权限。主动取消后不自动重订。

### SnapshotCache 持久化与防回退

- **记录格式**。元数据至少包含 `cluster_id, history_id, namespace, scope, revision, schema_version, sha256` 和 `payload`。scope 唯一标识环境、授权读取范围及键或发布集合。history_id 标识同一条 MVCC 历史，可由部署配置提供，不假定现有 v1 响应已包含该字段。revision 使用无损整数或十进制字符串。摘要覆盖有确定编码的作用域、版本及内容，排除摘要自身和本地采集时间。相同逻辑内容使用稳定键序。摘要用于检测损坏，来源可信性依赖认证连接与本地访问隔离。
- **提交**。同一范围串行写入，校验完整性、业务格式与版本后，在目标目录写入权限受限的临时文件，完成文件 fsync、原子 rename 和父目录 fsync。平台必须提供等价的持久替换保证或明确报告不支持。持久模式仅在成功后确认已落盘；失败时告警，保留内存中最近有效版本，重启仅接受完整校验通过的文件。不得缓存令牌、私钥和会话认领凭据。
- **读取**。先检查长度上限、来源、范围、格式和 SHA-256，再向消费者返回带缓存标记的内容。损坏、缺失和范围不匹配分别报告，不返回伪造的空快照。断联或重启读到本地版本时，仍须执行远端重同步。缓存不证明租约、实例存活、业务权限或写权。
- **版本比较**。同一历史和范围内，以已持久化及已应用版本的较高者为下限。低版本拒绝覆盖并告警，同版同摘要幂等，同版不同摘要隔离并告警。不同范围之间不得比较修订号。发布回滚以新 revision 引用旧内容。服务端旧备份恢复导致版本倒退时，停止自动应用，核对来源和业务水位，经显式批准切换历史标识并重新建立基线。不得自动删除旧缓存来消除冲突。仅凭本地文件不能检测本地与远端同时回退，灾备流程须独立核对权威记录。

### P1 会话与服务发现

1. `SessionLease` 处理 biz_type 0x42 反向探测与 K-01 普通会话，显式 TTL 租约另行续期。普通会话断线仅向原接入进程尝试恢复。失败后先查询注册归属和剩余租期，再决定是否重新注册。连接存活不等于租约有效。
2. `PortableSession` 显式选择 K-06，移交成功后轮换内存凭据、停止旧代次续期并重建 Watch。超时先核对租约和注册结果，禁止盲目重放移交或撤销。提供明确的失效和关闭通知。
3. `ServiceDiscovery` 提供注册、读取、变更通知与按代次注销。实例身份、启动代次、端点、服务版本和状态可独立核对。临时注册绑定租约，持久发布意图独立保存。通过单键目录版本提示或有界重读发现集合变化，租约自然到期也须被发现。旧进程不得删除新代次。服务就绪、摘流和业务所有权由调用方判断。

### P2 配置发布与目录适配

- `ConfigPublisher` 以不可变版本、清单摘要和活动指针发布。大内容先按上限分批写入并核对，再通过 kv.txn 比较旧版本并切换指针。冲突返回明确结果，写超时按发布 ID 回读。支持作用域灰度、审计与新版本回滚；节点实际应用进度独立报告。
- `DirectoryClient` 提供版本快照、条件更新、操作 ID 回读及冲突通知。Koris 只处理通用元数据。区域放置、路由 epoch、迁移隔离和主写权属于消费系统。禁止把租约、Watch 或客户端缓存当成跨系统事务。

### 阶段验收与消费方依赖

| 批次 | 必须通过的真实进程与故障测试 | PrivChat 对应阶段 |
|---|---|---|
| P0 | 旧连接 API 兼容；两种 TLS 策略成功及失配失败；订阅应答前推送、合并、慢消费溢出、压缩、断线重订；断电等效中断、损坏文件、跨范围读取、版本倒退、同版冲突及无网冷启动 | K1、K2 配置消费者 |
| P1 | 普通会话同节点恢复、节点丢失重注册、并发移交仅一次成功、旧代次注销无效、租约到期后目录收敛、摘流意图跨重启保留 | K3 注册与摘流 |
| P2 | 并发发布仅一次切换、半份内容不可见、超时结果回读、分批灰度和回滚、多区断联后目录重读及旧版本拒绝 | K2 发布工具升级，K4、K5 全球目录适配 |

按 P0 → P1 → P2 交付，分别记录服务端、协议和 Rust 客户端提交、操作系统、拓扑、故障注入点、恢复耗时及资源回收。复用 K-07 的长稳判定方法，检查任务数、队列、FD、Watch 与租约回收。Kotlin 验收数据不能替代 Rust 实测。PrivChat 端的 K0 始终独立，业务验收见 [GATE_MSG_ROUTING_SPEC §8](../privchat-docs/spec/02-server/GATE_MSG_ROUTING_SPEC.md#8-koris-可选控制面与全球协调)。

## KP-01～10 二进制迁移

[跨仓契约](https://github.com/privchat/koris-protocol/blob/main/SPEC.md) 取代客户端 JSON 线协议。原 v1 实测记录仅作对照。

客户端入口只接收 msgtrans 帧。服务端在 Hello 后记录会话，Bind 绑定凭据，业务调用及 Watch 投递时检查权限。KvPut 的常用形式直接借用消息体的键和值。复杂操作按字段号解码到内存模型，直接调用既有服务。历史 HTTP 网关位于 tests/fixtures，仅编入库测试。管理 HTTP、Raft 内部通道和存储格式独立演进。

Rust 支持显式 TTL 注册与续约、普通和可移交会话、命名空间 KV 及 CAS、条件发布和订阅。TTL 句柄撤销自身租约，不能按实例名称直接删除其他注册。可移交会话在成功交接后换发凭据。配置监听在鉴权拒绝时清空视图，重新授权后由调用方创建新监听。

服务端和 Rust SDK 按 Git 完整提交号引用上游，使用 cargo build --locked 构建。先构建服务端与 CLI，再在客户端设置 KORIS_BIN 指向服务端绝对路径并运行 cargo test --locked -- --include-ignored。Kotlin 侧提供真实跨语言脚本，参见其 README。

### KP-09 小包写入与尾延迟

普通 Put 通过鉴权和空间检查后，将已拥有的键值缓冲直接交给 Mutation。事务转换保留借用接口。WAL 单记录使用栈上描述符，多记录按原顺序追加。每个 WAL 仅保留容量不超过 64 KiB 的编码缓冲，超过上限的批次写完即释放。写线程跨批次复用命令与位置容器，不能跨批次持有旧载荷或完成回调。

不得用跳过同步、提前确认、放宽刷盘条件或引入组批等待来降低尾延迟。每轮使用新目录、相同 Release 客户端、相同持久化设置，预热后至少采集 10000 个成功应答，校验最终值。分别报告吞吐、P50、P99、P99.9、最大值和 WAL 同步指标。交错对照有一组 P99.9 退化时，不能宣布尾延迟达标。见[逐轮记录](docs/benchmarks/kp-write.md)。

### KP-09 Linux 分段诊断

单写入者实验须同时采集客户端耗时和服务端单调时钟。一个请求只允许一组完整、有序的提交和应用记录。后台提议重叠或阶段缺失时保留总时间并标记分段不可用，禁止用零补齐。分段统计必须在同一批慢请求上计算。生产二进制不包含探针。验收须用独占设备上的无探针交错对照和独立 fdatasync 对照，保留屏障、同步确认及 Raft 提交条件。
