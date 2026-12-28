# RP-12 · 多集群下的转发写队头阻塞

[基线 a780b38](https://github.com/privchat/Koris/commit/a780b38) 的读屏障重试保留。此次分别验证了续租超时导致服务端断连、转发写超时导致客户端收到 Unavailable 两条路径。最早一次异常只保留了部分堆栈，无法逐请求追溯。下列因果判断基于可控复现及对照。

## 复现与修复

客户端从 follower 进入。WriteForwarder 对同一目标复用单条连接。msgtrans 的会话 actor 等待 on_request 返回后才处理下一个请求。原逻辑在回调里等待 Leader 的 forward_write 及应答，多个独立客户端无法同时进入已有 Proposer。连续同步延迟在同一条连接上累加，队列同时阻塞业务写、租约和读取。单次最长 fsync 不足以预测超时。

1. 单独的 800 ms 停顿对照通过。另一次在每个 15 秒周期的前 6 秒给每次同步增加 350 ms，先记录 session keepalive timed out，随即 refresh_failed 主动关闭，客户端报 ConnectionClosed。约 0.93 秒后出现的同批转发错误属于后续事件。
2. 450 ms 组先记录 op=32、timeout=true、ttl_ms=3000，随即客户端请求 op=17（KvPut）返回 14。对照中两组请求耗时分别为 3364 和 3368 ms。两组都未重新选主。续租等待早于节点间转发的 3 秒上限到期，故不同请求可能先暴露不同症状。
3. 修复将已认证的转发写交给连接拥有的有界任务，允许复用现有批处理，保留独立应答。真实 msgtrans 单测用显式阻塞替代计时猜测，首个写未放行时后发请求必须先完成。另验 32 个阻塞写、超额拒绝、Ping、回复身份、恢复和关闭时回收。没有改动 WAL、Raft 多数派、租约有效期和 SDK 超时。

## Linux ARM64 对照

Colima，4 vCPU、4 GiB。每版同时运行三套独立三节点 mTLS 集群，每套 8 个 Kotlin/Native worker，时长参数 60 秒，含清理实际约 88～89 秒。对照版保留串行分发并加诊断。修复版三套均完成 3200 批，九个成员最终 revision 均为 3251，Watch 归零。每套 FD 最终为 23/23/25，选主次数保持 1。

| 每次增加 | 串行版 | 修复版 | 修复版三成员 WAL 最大值 ms |
|---|---|---|---|
| 350 ms | 14 秒，续租超时并关连接 | 通过 | 371 / 371 / 368 |
| 450 ms A | 11 秒，转发超时 | 通过 | 468 / 474 / 465 |
| 450 ms B | 11 秒，转发超时 | 通过 | 512 / 512 / 498 |

仅用临时 Linux 数据目录。测试库只加载到三个子进程，预热 6 秒后按单调时钟同步注入，每次仍执行真实系统调用。选择本轮脚本，分别指定对照与修复的 SERVER。TEST 是 Linux Native 测试文件，INTEROP 是 koris-kotlin 的 tools/koris-interop.py。

```bash
cc -Wall -Werror -O2 -shared -fPIC tools/peer-sync-delay.c -o /tmp/peer-sync-delay.so
export KORIS_TEST_SYNC_LIB=/tmp/peer-sync-delay.so KORIS_SOAK_LOG=1
export RUST_LOG=koris_raft::read_index=debug,koris_raft::peer=debug,koris::server::wire=debug
pids=()
for arm in 350 450 450b; do
  KORIS_TEST_SYNC_MS=${arm%b} python3 -Bu tools/peer-soak.py "$SERVER" "$INTEROP" "$TEST" 60 >"$arm.out" 2>"$arm.log" &
  pids+=("$!")
done
result=0
for pid in "${pids[@]}"; do wait "$pid" || result=1; done
unset KORIS_TEST_SYNC_LIB
exit "$result"
```

## 无人工延迟的联合长稳

修复版在同一台 4 vCPU / 4 GiB Linux ARM64 虚拟机并发运行三套三节点 mTLS 集群和六个独立单机，共 15 个服务进程。Kotlin/Native 每套集群 8 worker，负载 1800 秒，含释放与收敛检查均为 1829 秒。每个集群内副本一致，末次各节点选主计数为 1、Watch 为 0、FD 分别为 22/21/24。

| 集群 | 完成批次 | 最终 revision | WAL 最大同步 ms |
|---|---:|---:|---:|
| 1 |117500|118694|1868.6|
| 2 |117600|118795|490.0|
| 3 |117600|118795|1847.6|

共完成 352700 批。集群 1 和 3 共记录 3 次节点间 AppendEntries 超时（节点间操作 17，剩余预算 999 ms），复制随后恢复，未出现 ForwardWrite 超时或客户端 4/14 响应。集群 2 的一次 probe_transport 记录发生在同一连接正常断开约 3.5 ms 后，属于清理竞态。没有把 Raft 内部重试计为业务中断。此验证不覆盖持续失去多数派或任意时长的磁盘不可用。

工作区锁定依赖回归 589 通过、0 失败、2 默认忽略。quick_repair_child 由父测试启动，two_phase_commit_cost 单独 Release 通过。OpenRaft 192 项通过。真实会话阻塞测试另重复 20 次通过。GitHub Actions [52230522430](https://github.com/privchat/Koris/actions/runs/52230522430) 对应修复前的 RP-12 基线。

六组单机 K-07 都完成 8 周期，每周期 8 worker、25 轮，开启 K07_RATE_WINDOW。trim 仅用于测量可回收内存，未在服务端启用周期性强制回收。虚拟磁盘数据不计入独占 NVMe 验收。

| 组别 | 秒 | revision | 静置 RSS KiB | trim RSS KiB | FD | Watch |
|---|---:|---:|---:|---:|---:|---:|
| idle | 2506 | 1 | 28884 | 24280 | 19 | 0 |
| put-compact | 2670 | 160001 | 50372 | 43908 | 19 | 0 |
| put | 2671 | 160001 | 206568 | 157868 | 19 | 0 |
| session-compact | 2876 | 161729 | 59824 | 53264 | 19 | 0 |
| watch-compact | 2857 | 161745 | 53848 | 46248 | 19 | 0 |
| watch | 2865 | 161745 | 281112 | 198320 | 19 | 0 |

## 持续集成

Koris Linux 的 peer-pressure 作业在 main 推送和手动触发时构建当前 Release 服务端，使用固定提交的 Kotlin/Native 客户端。三个集群分别施加 350、450、450 ms 延迟。脚本选择 follower 作为连接入口，核对所有成员的实际同步耗时、最终 revision、Watch 和 FD。任何一组失败都会使作业失败。测试库仅对临时服务端进程加载。

## RP-13 共享宿主故障分离实验

在一次性 Linux 环境中准备 Release 服务端、同版本 Kotlin/Native 测试可执行文件与 SDK 工具目录。通过只加载到测试子进程的 shim 延迟 raft-wal 线程，始终调用真实 fsync/fdatasync。

```sh
cc -Wall -Werror -O2 -shared -fPIC tools/peer-sync-delay.c -o /tmp/peer-delay.so
python3 -Bu tools/instance-pressure.py target/release/koris \
  ../koris-kotlin/tools/koris-interop.py \
  ../koris-kotlin/build/bin/linuxArm64/debugTest/test.kexe /tmp/peer-delay.so
```

三个进程的目录和端口独立。每个进程使用两条 Tokio worker 线程，客户端各八个 worker。基线为 496d6dd。历史 K-07 只有 15 秒粒度的采样，没有同期的每请求跟踪。以下实验能够分别复现两个机制，不能证明先前每一次失败都是同一个物理资源引起。

1. 暂停 SDK 进程 3.65 秒，未暂停服务端。基线普通 Put 成功，绑定 8 秒租约的 Session 和 Watch 在第一次探测超时后被服务端关闭，日志为 probe_transport 或 probe_timeout。修改后 Session 在同连接恢复。若 Watch 本身在等待事件，暂停超过测试调用方的 3 秒期限仍会产生等待超时。这个边界不由租约补探测覆盖。
2. 将测试 WAL 线程每次同步额外延迟 2250 ms。原先一批写入等待前批完成再刷自身 WAL，两轮串行已超过 4 秒。直连 Put、Session 和 Watch 的写请求都可看到 4。达到排队预算的操作现在在提交前被拒绝。故障注入校验明确拒绝与撤除故障后的可用性，不能把拒绝计作成功吞吐。
3. 修复版 Linux ARM64 连跑三轮。Session 暂停 3.8 秒后确认实际发出补探测、连接未关闭、800 次业务写入完成。Watch 的 750 ms 延迟组完成 800 次写入。Put 的 2250 ms 延迟组返回 8，解除后新批次 800 次写入和 revision 增量一致。另跑三组三节点并发延迟 350 / 450 / 450 ms，每组 2400 次操作。网络隔离复验多数派 3.551 秒选出新 Leader，重连后收敛到 601。
