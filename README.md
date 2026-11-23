# geoip-extract

`geoip-extract` 是一个 Rust 命令行工具，用于从 V2Ray/Xray `geoip.dat` 中提取一个或多个国家/标签的 IPv4、IPv6 CIDR 列表。

支持自然排序、精确合并、内置特殊用途网段、黑白名单、URL 下载以及简单的模板输出。

## 快速开始

```sh
cargo build --release --locked
./target/release/geoip-extract
```

无参数运行会从 [Loyalsoldier/geoip](https://github.com/Loyalsoldier/geoip) 下载最新数据库，使用可执行文件旁的 `_work` 作为工作目录，生成：

```text
_work/cn.v4.lst
_work/cn.v6.lst
```

生成多个标签：

```sh
geoip-extract --tags cn,hk,us --optimize yes
```

使用本地数据库：

```sh
geoip-extract --work-dir ./data --source geoip.dat --tags cn
```

应用黑白名单：

```sh
geoip-extract --tags cn \
  --whitelist-file allow.lst \
  --blacklist-file deny.lst
```

根据模板生成 RouterOS 文件：

```sh
geoip-extract --tags cn \
  --template ros-v4.tpl,ros-v6.tpl \
  --template-output ros-v4.rsc,ros-v6.rsc
```

运行 `geoip-extract --help` 查看完整参数和示例。

## 主要特性

- 本地路径或 HTTP/HTTPS 数据源，带下载进度和一次失败重试；
- 多标签合并，自动分离 IPv4 和 IPv6；
- CIDR 数值排序、去重和无损合并；
- 黑白名单支持混合双栈、注释和文件输入；
- 黑名单命中时强制删除整条输出 CIDR；
- 简单模板变量、循环和条件输出；
- 输出先写临时文件，再替换目标文件；
- 无需 `protoc`，可直接使用 Cargo 构建。

## 文档

- [使用指南](docs/usage.md)：从无参数运行到黑白名单和模板输出；
- [设计说明](docs/design.md)：数据流、CIDR 规则、工作目录和写入策略；
- [更新历史](docs/history.md)：功能变更记录，提交代码前同步更新。

## 构建与验证

```sh
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked
```

## 数据格式与来源

默认数据源：

```text
https://raw.githubusercontent.com/Loyalsoldier/geoip/release/geoip.dat
```

`geoip.dat` 使用 V2Ray GeoIP Protobuf 格式。本工具不读取 MaxMind MMDB 或 `geosite.dat`。

数据库内容、准确性和许可由数据提供方决定；本工具只负责解码、筛选和输出。使用或再分发默认数据库前，请查看 [Loyalsoldier/geoip](https://github.com/Loyalsoldier/geoip) 的数据说明与许可证。

## License

项目代码按 `Cargo.toml` 中声明的 MIT License 发布。
