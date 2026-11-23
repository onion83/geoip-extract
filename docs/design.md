# 设计说明

## 目标

`geoip-extract` 将 V2Ray/Xray `geoip.dat` 中选定标签的 CIDR 转换为路由器、防火墙和代理工具容易使用的文本文件。

设计侧重：输出地址集合可解释；优化不扩大集合；输入失败时保护已有文件；IPv4、IPv6 和多标签共用处理流程；黑白名单与模板保持简单。

## 数据流

```text
本地文件或 URL
       ↓
下载 / 读取 geoip.dat
       ↓
Protobuf 解码一次
       ↓
按 tags 提取并拆分 IPv4 / IPv6
       ↓
private → whitelist → blacklist → optimize
       ↓
CIDR 文本及模板输出
```

数据库完整读入内存并解码。常见的数十 MiB DAT 文件适合这一实现；解码后的内存占用高于源文件。

## GeoIP 格式

工具读取 `GeoIPList.entry`、`GeoIP.country_code`、`GeoIP.cidr`、`CIDR.ip`、`CIDR.prefix` 和 `GeoIP.inverse_match`。

IP 字节长度为 4 时识别为 IPv4，为 16 时识别为 IPv6。地址按网络字节序转换，输出前清除主机位。目标条目设置 `inverse_match` 时直接报错，因为反向集合不能安全解释为普通 CIDR 列表。

标准 DAT 没有数据库版本或构建时间字段。下载时间、来源和文件哈希属于外部元数据，不从 DAT 内容推断。

## 数据源和重试

默认主源：

```text
https://raw.githubusercontent.com/Loyalsoldier/geoip/release/geoip.dat
```

备用源：

```text
https://cdn.jsdelivr.net/gh/Loyalsoldier/geoip@release/geoip.dat
```

连接超时为 30 秒；读取连续 30 秒没有进展时失败；单次完整请求最长 600 秒。默认主源发生 HTTP、连接、读取错误或内容长度不完整时，切换到 jsDelivr 备用源重试一次。自定义 URL 只重试自身，不会改用默认数据库或备用源。

成功下载并完成解析、规则处理和输出暂存后，数据保存为工作目录下的 `geoip.dat`。

## 工作目录

默认工作目录是可执行文件所在目录下的 `_work`。`--work-dir` 可以覆盖它。

本地数据库、名单、CIDR 输出、模板和下载缓存都必须位于工作目录内。规范化路径后会检查边界，阻止 `..` 或符号链接指向目录之外。工作目录自动创建，输出子目录不会自动创建。

## 标签和文件名

`--tags` 支持逗号分隔及重复指定。标签转为小写、trim 并按首次出现顺序去重。

- 单标签：`cn.v4.lst`、`cn.v6.lst`；
- 多标签：`cn-hk-us.v4.list`、`cn-hk-us.v6.list`。

未指定 `--ipv4` 或 `--ipv6` 时生成双栈。

## CIDR 规则

每种地址族依次处理内置 private/special-use、数据库、白名单、黑名单和优化。

白名单已被现有 CIDR 完整覆盖时记录 `SKIP`，否则加入结果。黑名单与输出 CIDR 只要重叠，就删除整条输出 CIDR，不拆分剩余范围。

黑白名单彼此相同、包含或被包含时，参与冲突的双方规则都取消；数据库原条目不因此改变。

优化仅执行集合等价变换：去重、删除已覆盖子网、递归合并完整兄弟网段。不会填补地址空洞。

## 注释和模板

名单支持 `IP或CIDR # 注释`。空行、整行注释和无效地址忽略；有效但带主机位的 CIDR 会规范化。重复规则的注释用 ` | ` 合并。

普通 CIDR 文件不含注释。模板可通过 `$geoip-extract-item-comment` 使用注释，且不会自动进行 RouterOS、HTML 或 shell 转义。

模板只实现已知变量替换、非嵌套循环和基于变量是否为空的条件输出，不执行命令，不支持比较、`else` 或嵌套循环。文件名必须含独立的 `v4`、`v6`、`ipv4` 或 `ipv6` 标记。

未知变量产生 warning 并保留原表达式；结构错误终止生成。

## 写入策略

CIDR 文件、模板输出和下载缓存先写入同目录临时文件并同步，再替换目标文件，避免留下半个文件。

每个文件独立替换，不提供多文件事务。后续替换失败时，较早的文件可能已经更新。

## 测试重点

自动化测试覆盖 Protobuf 解码、双栈分离、CIDR 集合等价性、HTTP 长度与重试、黑白名单冲突和删除、注释、工作目录边界、模板语法、CLI 帮助及旧参数拒绝。
