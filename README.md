# ashare-hots

多平台 A 股热门股票榜单聚合库，同时提供 CLI 与 SDK。

它把 8 个平台的公开热门榜接口聚合为一个综合榜单：候选股票至少在 3 个平台
上榜，按各平台上榜名次的平均值排序。口径与
[ashare-hots](https://github.com/fireinrain/ashare-hots) 的 Python 版完全一致，
本库是其在 Rust 中的等价实现，行为、接口与输出逐项对齐。

```rust
use ashare_hots::HotRankClient;

fn main() -> ashare_hots::Result<()> {
    let client = HotRankClient::new();
    let snapshot = client.snapshot(10, 3, None)?;

    for stock in &snapshot.top {
        println!(
            "{:2}  {}  {:?}  avg={:.2}",
            stock.rank, stock.code, stock.name, stock.avg_rank
        );
    }
    Ok(())
}
```

---

## 目录

- [特性](#特性)
- [安装](#安装)
- [快速开始](#快速开始)
- [API 参考](#api-参考)
- [数据模型](#数据模型)
- [数据源配置](#数据源配置)
- [命令行](#命令行)
- [平台与接口说明](#平台与接口说明)
- [综合排名算法](#综合排名算法)
- [失效自检](#失效自检)
- [与 Python 版的差异](#与-python-版的差异)
- [已知限制](#已知限制)
- [开发与测试](#开发与测试)
- [许可证](#许可证)

## 特性

- **八平台聚合**：东方财富、同花顺、开盘啦、通达信、雪球、财联社、淘股吧、大智慧
- **并发取数**：线程池并行请求，默认 8 个 worker，单平台失败不影响整体
- **类型安全**：全部返回值是 Rust 结构体与枚举，字段有明确语义，非法状态无法构造
- **富信息回填**：概念标签、涨停原因、连板数、价格、涨幅、热度跨平台互补
- **显式降级**：每平台状态为 `ok` / `disabled` / `empty` / `fail: 原因`，绝不静默吞错
- **失效自检**：逐平台探测连通性与解析行数，并探活聚合页兜底入口
- **零网络测试**：49 个用例基于真实接口报文快照，可离线复现
- **可替换传输层**：`Transport` trait 只要求 3 个方法，便于注入 Mock 实现

## 安装

需要 Rust 1.85 及以上（使用 2024 edition）。

### 作为依赖

```bash
cargo add ashare-hots
```

### 作为命令行工具

```bash
cargo install ashare-hots
ashare-hots --check
```

### 从源码构建

```bash
git clone https://github.com/fireinrain/ashare-hots-rs.git
cd ashare-hots-rs
cargo build --release
./target/release/ashare-hots --check
```

### 版本说明

当前版本 `0.1.0`。版本号唯一来源是 [Cargo.toml](Cargo.toml) 的 `version`，
运行时可通过 `ashare_hots::VERSION` 读取：

```rust
println!("{}", ashare_hots::VERSION);   // 0.1.0
```

## 快速开始

### 综合榜单

```rust
use ashare_hots::HotRankClient;

let client = HotRankClient::new();
let snapshot = client.snapshot(10, 3, None)?;

println!("{}", snapshot.snapshot_time_text());   // 2026-12-03T02:06:29.959017+08:00
println!("{:?}", snapshot.ok_platforms);         // [Em, Ths, Kpl, ...]
for stock in &snapshot.top {
    println!(
        "{:2}  {}  {}  avg={:.2}  platforms={}",
        stock.rank,
        stock.code,
        stock.name.as_deref().unwrap_or_default(),
        stock.avg_rank,
        stock.platform_count
    );
}
```

输出示例：

```
 1  000158  常山北明  avg=2.43  platforms=7
 2  600410  华胜天成  avg=2.50  platforms=8
 3  002261  拓维信息  avg=3.71  platforms=7
```

### 单平台榜单

```rust
let stocks = client.platform_top(ashare_hots::PlatformKey::Tdx, 10);
for stock in &stocks {
    println!("{} {} {:?} {:?}", stock.rank, stock.code, stock.name, stock.board);
}
```

### 便捷函数

无需管理客户端生命周期时，可用模块级函数：

```rust
use ashare_hots::{check, platform_top, snapshot, PlatformKey};

let snap = snapshot(10, 3, None)?;                       // 取一次综合榜单
let report = check(None)?;                               // 跑一次失效自检
let stocks = platform_top(PlatformKey::Em, 5, None)?;    // 取单平台榜单
```

## API 参考

### `HotRankClient`

编排取数、解析、排名与自检的主入口。

```rust
let client = HotRankClient::builder()
    .config(ashare_hots::SourcesConfig::default())
    .timeout(20.0)
    .max_workers(8)
    .build();
```

| 构建项 | 说明 |
| --- | --- |
| `config` | 数据源配置，缺省读取工作目录 `sources.json`，再回落内置默认 |
| `config_path` | 按路径加载 `sources.json`，显式路径缺失返回 `Error::ConfigNotFound` |
| `transport` | 自定义传输层（`Arc<dyn Transport>`），主要用于测试 |
| `http_transport` | 传入预配置的 `HttpTransport`，共享连接池 |
| `timeout` | 单请求超时秒数，默认 `DEFAULT_TIMEOUT`（20 秒） |
| `max_workers` | 并发取数的最大线程数，默认 `DEFAULT_MAX_WORKERS`（8） |

| 方法 | 返回 | 说明 |
| --- | --- | --- |
| `fetch(keys)` | `Result<BTreeMap<PlatformKey, PlatformResult>>` | 并行取数并解析指定平台，`None` 表示全部 |
| `fetch_one(key)` | `PlatformResult` | 取单个平台，失败被收敛进结果而不抛出 |
| `snapshot(top_n, min_platforms, keys)` | `Result<HotRankSnapshot>` | 取全量数据并生成综合榜单 |
| `platform_top(key, n)` | `Vec<HotStock>` | 取单个平台榜单前 n 名 |
| `check()` | `Result<HealthReport>` | 逐平台探测 + 聚合页探活 |
| `config()` / `timeout()` / `max_workers()` | 只读访问器 | 查看当前生效设置 |
| `close()` | `()` | 释放传输层资源 |

### 模块级便捷函数

| 函数 | 说明 |
| --- | --- |
| `snapshot(top_n, min_platforms, config_path)` | 一次性综合榜单 |
| `check(config_path)` | 一次性失效自检 |
| `platform_top(key, n, config_path)` | 一次性单平台榜单 |
| `load_sources_config(path)` | 加载数据源配置 |
| `aggregate(results, top_n, min_platforms)` | 直接对已解析数据做综合排名 |
| `fill_names(results)` | 跨平台回填缺失的股票名 |
| `extract_code(value)` | 从 `SH600410` / `sz000158` 等提取 6 位代码 |
| `parse_platform(key, payload)` | 用对应平台的解析器解析原始载荷 |
| `decode_payload(raw)` | 多编码解码响应体为 JSON |
| `now_cst()` | 当前中国标准时间（UTC+8） |

### 自定义传输层

`Transport` 是 trait，实现以下三个方法即可：

```rust
use ashare_hots::{Error, PlatformKey, Transport};
use serde_json::Value;

struct MyTransport;

impl Transport for MyTransport {
    fn fetch(&self, key: PlatformKey, url: &str, timeout: f64) -> ashare_hots::Result<Value> {
        // 返回已解码的 JSON 载荷，失败时返回 Error::Transport
        Err(Error::Transport(format!("{key} unreachable")))
    }

    fn probe(&self, url: &str, timeout: f64) -> ashare_hots::Result<()> {
        Ok(())
    }

    fn close(&self) {}
}
```

注入方式：

```rust
use std::sync::Arc;

let client = HotRankClient::builder()
    .transport(Arc::new(MyTransport))
    .build();
```

## 数据模型

### `HotStock`

单个平台榜单中的一条记录。

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `rank` | `usize` | 平台内名次，1 为最热 |
| `code` | `String` | 6 位 A 股代码，不含交易所前缀 |
| `name` | `Option<String>` | 股票名，平台未提供时为 `None` |
| `price` | `Option<f64>` | 最新价 |
| `pct` | `Option<f64>` | 涨跌幅（%） |
| `heat` | `Option<f64>` | 平台原生热度值，量纲各平台不同 |
| `concepts` | `Vec<String>` | 概念 / 板块标签 |
| `reason` | `Option<String>` | 涨停原因或简析 |
| `board` | `Option<String>` | 连板描述，如 `5连板` |

### `PlatformResult`

单平台解析结果与状态。

| 字段 / 方法 | 说明 |
| --- | --- |
| `key` / `label` / `depth` | 平台标识、中文名、采样深度 |
| `status` | `PlatformStatus` 枚举：`Ok` / `Disabled` / `Empty` / `Fail` |
| `error` | 失败原因，仅 `Fail` 时有值 |
| `stocks` | 解析出的榜单行 |
| `status_text()` | 契约字符串：`ok` / `disabled` / `empty` / `fail: 原因` |
| `top(n)` | 取前 n 名 |

### `AggregateStock`

综合榜单中的一条记录。

| 字段 | 说明 |
| --- | --- |
| `rank` | 综合名次，1 为最热 |
| `code` / `name` | 代码与跨平台回填后的股票名 |
| `avg_rank` | 上榜平台名次的算术平均 |
| `platform_count` | 上榜平台数 |
| `ranks` | 各平台名次，未上榜为 `None` |
| `best_platforms` | 名次最优的平台中文名列表 |
| `price` / `pct` / `concepts` / `reason` / `board` | 跨平台回填的富信息 |

### `HotRankSnapshot`

一次聚合的不可变快照。

| 字段 / 方法 | 说明 |
| --- | --- |
| `snapshot_time` | 快照时间（UTC+8） |
| `algorithm` | 综合算法描述 |
| `min_platforms` / `top_n` | 本次口径 |
| `config_source` | 配置来源 |
| `results` | 各平台结果，按平台顺序 |
| `ok_platforms` | 返回了行的平台 |
| `top` | 综合榜单 |
| `unavailable()` | 非 `ok` 的平台结果 |
| `platform_top(key, n)` | 取指定平台前 n 名 |
| `snapshot_time_text()` | ISO 时间文本 |
| `to_payload()` | 生成与 Python 版 `--json` 兼容的 `serde_json::Value` |

### `HealthReport`

自检报告。

| 字段 / 方法 | 说明 |
| --- | --- |
| `platforms` | 各平台探测结果 |
| `aggregator_page` | 聚合页 URL |
| `aggregator_ok` | 聚合页是否可达 |
| `aggregator_error` | 探活失败原因 |
| `healthy()` | 所有启用平台正常且聚合页可达时为 `true` |

### 错误类型

所有可失败接口返回 `ashare_hots::Result<T>`，错误类型 `Error` 与 Python 版异常一一对应：

| 变体 | 触发场景 | 消息格式 |
| --- | --- | --- |
| `Transport` | 请求失败、解码失败、探活失败 | 已是完整消息，如 `请求失败：timeout` |
| `InvalidJson` | 响应在三种编码下均非合法 JSON；或 CLI 序列化 JSON 失败 | `响应不是合法的 JSON` |
| `ConfigNotFound` | 显式指定的配置文件不存在 | `配置文件不存在：<路径>` |
| `ConfigNotObject` | 配置文件根节点不是对象 | `配置文件根节点必须是对象：<路径>` |
| `ConfigJson` | 配置文件不是合法 JSON | `配置文件解析失败：<原因>` |
| `Io` | 读取配置文件失败 | `配置文件读取失败：<原因>` |
| `UnknownPlatform` | 平台 key 不在支持集合内 | `未知平台 key：<key>` |
| `InvalidArgument` | 参数非法，如 `top_n = 0` | 具体原因 |
| `Parse` | 载荷结构不符合预期 | `解析失败：<原因>` |

`Transport` 携带完整消息、不再二次加前缀，因此 `error.to_string()` 可直接作为日志与
`fail: <原因>` 的展示文本，与 Python 版 `str(TransportError)` 输出一致。

## 数据源配置

`HotRankClient` 默认读取**工作目录**下的 `sources.json`；文件不存在时回落内置默认。
显式传入不存在的路径会返回 `Error::ConfigNotFound`，避免拼错路径后静默用默认值。

```json
{
  "urls": {
    "em": "https://emappdata.eastmoney.com/stockrank/getAllCurrentList"
  },
  "disabled": ["cls"],
  "aggregator_page": "http://wzslinker.top/companys/情绪为王-01八一热榜.html"
}
```

| 键 | 说明 |
| --- | --- |
| `urls` | 覆盖内置接口地址，未知 key 会告警并忽略 |
| `disabled` | 禁用平台：不请求、不进综合、不计入自检失败 |
| `aggregator_page` | 聚合页兜底入口，自检时探活 |

加载与使用：

```rust
use std::path::Path;

use ashare_hots::{load_sources_config, HotRankClient};

let config = load_sources_config(Some(Path::new("custom.json")))?;
println!("{}", config.source);          // 配置来源
println!("{:?}", config.enabled());     // 未被禁用的平台

let client = HotRankClient::builder().config(config).build();
let snapshot = client.snapshot(10, 3, None)?;
```

## 命令行

```bash
ashare-hots                  # 人类可读的综合前十
ashare-hots --json           # JSON 输出到 stdout
ashare-hots --json out.json  # JSON 写入文件
ashare-hots --check          # 失效自检，失效时退出码 1
ashare-hots --top 20 --timeout 30 --config custom.json
```

| 参数 | 默认 | 说明 |
| --- | --- | --- |
| `--json [FILE]` | 不输出 JSON | 省略值或 `-` 表示 stdout，可跟文件路径 |
| `--top N` | `10` | 综合榜单取前 N |
| `--timeout S` | `20` | 请求超时秒数 |
| `--config PATH` | 自动查找 | `sources.json` 路径 |
| `--check` | 关闭 | 只做失效自检 |

人类可读输出示例：

```
综合前十（2026-12-03T02:06:29.959017+08:00，上榜平台平均名次口径）
 1  常山北明  000158  东财:2 同花顺:2 开盘啦:3 通达信:2 雪球: - 财联社:3 淘股吧:4 大智慧:1
 2  华胜天成  600410  东财:1 同花顺:1 开盘啦:1 通达信:1 雪球:8 财联社:2 淘股吧:3 大智慧:3
 3  拓维信息  002261  东财:3 同花顺:5 开盘啦:2 通达信:3 雪球: - 财联社:5 淘股吧:6 大智慧:2
```

`--check` 输出示例：

```
配置来源：builtin-defaults
  em   东财     OK      rows=100
  ths  同花顺    OK      rows=100
  kpl  开盘啦    OK      rows=50
  tdx  通达信    OK      rows=100
  xq   雪球     OK      rows=2
  cls  财联社    OK      rows=30
  tgb  淘股吧    OK      rows=50
  dzh  大智慧    OK      rows=100
  agg  聚合页    OK
自检结果：通过
```

退出码：`0` 正常；`1` 自检未通过或运行期出错。

## 平台与接口说明

| key | 平台 | 方式 | 采样深度 | 名次来源 | 富信息 |
| --- | --- | --- | --- | --- | --- |
| `em` | 东方财富 | POST JSON | 100 | `rk` 或列表顺序 | 无 |
| `ths` | 同花顺 | GET | 100 | `order` | 热度、概念 |
| `kpl` | 开盘啦 | GET（代理） | 50 | 第 5 列 | 涨跌幅 |
| `tdx` | 通达信 | GET（代理） | 100 | `ranking` 列 | 价格、概念、原因、连板 |
| `xq` | 雪球 | GET（代理） | 100 | 列表顺序 | 热度、价格、涨跌幅 |
| `cls` | 财联社 | GET（代理） | 30 | 列表顺序 | 价格、涨跌幅 |
| `tgb` | 淘股吧 | GET（代理） | 50 | `ranking` | 热度、概念、原因、连板 |
| `dzh` | 大智慧 | GET | 100 | 列表顺序 | 热度值 |

几点实现细节：

- **东方财富必须带 `Content-Type: application/json`**，否则接口返回
  `{"status":-1,"data":null}`。这是实际接入时最容易踩的坑。
- 东方财富需 POST 一个 `{"pageNo":1,"pageSize":100}` 的 body，空 body 只回 10 行。
- 通达信返回 `[[meta], [header], row, ...]` 的数组结构，需按 header 的列名取值。
- 雪球返回的是少量行而非 100 行，`depth` 只用于名次裁剪，不影响解析。
- 雪球榜单会混入港股（如 `00700`），`extract_code` 对不足 6 位的代码返回空串，
  这些条目会被丢弃。
- `wzslinker.top` 是上游作者自建的代理，用于转发跨域或需特殊签名的接口。

## 综合排名算法

1. **名次索引**：按各平台 `depth` 裁剪，超出深度的名次不计入（避免短榜单被稀释）。
2. **候选资格**：至少在 `min_platforms`（默认 3）个平台出现，防止单平台刷榜。
3. **得分**：上榜平台名次的算术平均，越小越热。
4. **同分裁决**：上榜平台数多者优先。
5. **排序**：按 `(平均名次, -上榜平台数)` 升序，取前 `top_n`。

代码位置：[ranking.rs](src/ranking.rs)。

## 失效自检

`check()` / `--check` 分两步：

1. **逐平台探测**：请求并解析每个启用平台，记录状态与行数。
2. **聚合页探活**：请求兜底聚合页，非 2xx 视为不可达。

任一启用平台非 `ok` 或聚合页不可达，`healthy()` 即为 `false`，CLI 退出码为 1。
禁用平台不计入失败判定。

```rust
use ashare_hots::{check, PlatformStatus};

let report = check(None)?;
if !report.healthy() {
    for (key, result) in &report.platforms {
        if result.status != PlatformStatus::Ok {
            println!("{key} {}", result.status_text());
        }
    }
}
```

## 与 Python 版的差异

| 方面 | Python 版 | 本库 |
| --- | --- | --- |
| 依赖 | httpx / orjson / pydantic | ureq / serde_json / thiserror |
| 并发 | 线程池并行（默认 8） | 显式线程池（默认 8） |
| 数据模型 | Pydantic 不可变模型 | Rust 结构体与枚举 |
| 平台标识 | 字符串 key | `PlatformKey` 枚举，非法 key 编译期拒绝 |
| 配置缺失 | 显式路径缺失抛错 | `Error::ConfigNotFound` |
| 编码兼容 | utf-8 → gbk → gb18030 | utf-8 → gbk → gb18030 |
| JSON 输出 | `orjson` 缩进 2 | `serde_json` 缩进 2 |
| 测试 | 70 个用例 | 50 个用例，基于真实报文 |

## 已知限制

- 接口由第三方站点提供，**无 SLA 保证**，结构变更可能导致解析失败；
  请用 `--check` 或 `check()` 做定期巡检。
- 综合名次与上游「聚合页」展示的名次口径不同，两者不应直接比较。
- 各平台热度值量纲不同，`heat` 仅在同一平台内可比，不参与综合计算。
- 雪球榜单可能包含港股，非 6 位代码会被丢弃。
- 数据仅供研究参考，不构成投资建议。

## 开发与测试

```bash
cargo fmt --all -- --check                               # 格式检查
cargo clippy --all-targets --all-features -- -D warnings  # 静态检查
cargo test                                               # 运行测试
```

测试位于 `tests/`，使用 `tests/fixtures/` 中记录的真实接口报文，
**不依赖网络**。覆盖范围：

| 文件 | 覆盖内容 |
| --- | --- |
| `test_parsers.rs` | 8 平台解析器、代码提取、空载荷容错 |
| `test_ranking.rs` | 名次索引、深度裁剪、综合排序、同分裁决、名称回填 |
| `test_client.rs` | 并发编排、失败/禁用/空结果状态、自检、JSON 契约 |
| `test_config.rs` | 配置加载、覆盖、回落、异常路径 |
| `test_fetch.rs` | 多编码解码、BOM 去除、fixture 往返 |

项目结构遵循仓库根目录的 [AGENTS.md](AGENTS.md)。

## 许可证

MIT。本库为独立实现，未复制上游代码。上游接口与数据归各平台所有，
使用前请自行确认各平台的服务条款。