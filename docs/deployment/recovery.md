# Koris 备份、灾备与发布验收

## 建立恢复点

- 根据可接受的数据损失设置周期和 revision 阈值。示例参数为 `--backup-dir /mnt/backup/n0 --backup-interval-secs 300 --backup-every-revisions 10000 --backup-retain 8`。每个成员用独立目录和独立于数据盘的故障域。按最近一次成功且可恢复的备份年龄告警，不能用定时器间隔承诺 RPO。
- 周期文件为带校验和的 .fbak。离线 backup 生成原始数据库镜像，先处理本地 WAL。升级安全镜像若有对应的同名 .wal 目录，必须整组保存和校验。禁止混用其他历史的 WAL。备份可能包含身份和认证资料，限制权限、加密保存，并另存可信的校验清单。
- 记录构建版本、产物哈希、成员和集群 ID、拓扑、已确认业务水位、备份时间及 revision。真实损失要用业务流水对账，revision 差值不等于丢失的请求数。

## 故障处理

1. 先隔离写入口并停止自动拉起。多数派健康时按成员替换流程恢复副本，禁止把旧投票状态带回活动集群。失去多数派时优先恢复原成员和原卷，禁止直接引导第二个集群。
2. 完整保留原卷、WAL、快照和日志。仅对已停止的成员执行离线操作。使用对应成员原始 ID 和全新输出路径。例子适用于单成员，路径需事先核实。

```sh
koris --node-id "$ID" --data-dir "$STOPPED" backup --out "$NEW_IMAGE"
koris --node-id "$ID" --data-dir "$EMPTY" restore "$VERIFIED_IMAGE"
koris --node-id "$ID" --data-dir "$EMPTY" fsck
```

3. 首选空目录。不要将 --force 当作解锁手段。它只允许显式回退目标库 revision。发现 .koris-restore-pending 时保留现场，用另一空目录恢复，禁止直接删除标记启动。fsck 通过仍需读回验收。不要在恢复期间并发启动或执行其他管理命令。
4. 同拓扑整组恢复仅用已停写并确认追平的对应成员备份，先确认旧集群完全隔离，每个成员恢复自己的镜像、证书和配置，禁止将一份镜像复制成多个投票者。成员不全、来源不明或集群身份不同则停止。演练不覆盖永久丢失多数派后的强制重建。
5. 在隔离网络确认唯一 Leader、成员及集群身份、revision 收敛，读回哨兵与业务样本，核查认证、TTL 和权限。验证新写及重启读回后，重建客户端会话、刷新缓存并从有效水位重订 Watch。历史回退必须经授权重新建立客户端基线，禁止自动绕过防回退。对账通过后再开放流量。

## 发布候选验收

```sh
cargo build --locked --release -p koris --bin koris --bin korisctl --example deploy_probe
python3 -Bu tools/release-recovery.py target/release "$EXPECTED_VERSION"
```

要求本机 OpenSSL 支持 -addext。使用临时目录与回环端口，工具强杀的仅是自己创建的测试进程。核对两个程序名称与预期版本、保存输出 SHA-256 和提交 SHA。单节点从 restore 开始计时到新写读回，三节点从逐成员恢复开始到新写在三成员收敛。计时不含下载、人工决策、入口切换与对账。固定测试数据下周期镜像故意少一笔，离线补放不得丢失已确认写入。演练失败、CI 不全、产物变化、升级回退不明确时暂停发布。仅将正式构建的服务端、CLI、许可证和来源声明纳入交付，测试探针不随包发布。
