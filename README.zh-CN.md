# PicViewer

[English](README.md) | [简体中文](README.zh-CN.md)

基于 Rust 的跨平台图片查看器。打开文件夹中的一张图片后，会把同目录下的其他图片加载到底部缩略图，可用鼠标点选或切换上一张 / 下一张。

不带路径时，`picviewer` 打开空窗口。可以用「选择图片」、`⌘O` / `Ctrl+O`，或在命令行传入图片路径。界面语言跟随系统，支持简体中文、繁體中文、English 和日本語。

## 功能

- 打开并按窗口适应显示常见图片
- 自动扫描同目录图片，生成底部缩略图
- 点击缩略图，或使用「上一张 / 下一张」切换
- 键盘：左右方向键或空格切换，Esc 退出
- 支持命令行传入图片路径，也可在窗口里用文件对话框打开
- 界面语言跟随系统，支持简体中文、繁體中文、English 和日本語
- 标题栏显示文件名、像素尺寸、文件大小和格式
- 带透明通道的图片铺在棋盘格上

## 支持格式

JPEG、PNG、GIF（第一帧）、WebP、BMP、TIFF、ICO、TGA、QOI、PNM、HDR、OpenEXR、DDS、Farbfeld、AVIF。

## 环境要求

- 支持 2024 edition 的 [Rust](https://rustup.rs) stable（1.95 或更新版本）

在 Linux 上，图形界面还需要窗口系统的开发库。Debian 或 Ubuntu：

```bash
sudo apt-get install build-essential pkg-config \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libwayland-dev \
  libgl1-mesa-dev libx11-dev
```

## 编译和运行

```bash
cargo run
cargo run -- /path/to/photo.jpg
```

在 macOS 和 Linux 上，`./restart.sh` 会重新编译并启动。它会先停掉本仓库之前编译出来的进程，这样新的可执行文件才能覆盖旧文件。

```bash
./restart.sh                         # 调试构建
./restart.sh --release               # 发布构建
./restart.sh -- /path/to/photo.jpg   # 其余参数原样传给程序
```

## 命令行

第一个参数是图片路径。打开后会列出同一文件夹里其他受支持的图片。

```bash
picviewer
picviewer /path/to/photo.jpg
```

## 快捷键

| 按键 | 作用 |
| --- | --- |
| `←` / `↑` | 上一张 |
| `→` / `↓` / `空格` | 下一张 |
| `⌘O` / `Ctrl+O` | 打开图片 |
| `Esc` | 退出 |

## 打包

仓库里带了打包脚本。从源码编译时不必使用它们。

| 脚本 | 产物 |
| --- | --- |
| `./package-mac.sh` | 在 macOS 上生成 `dist/PicViewer.app` 和对应的 zip |
| `./package-deb.sh` | 生成 `dist/picviewer_<版本>_amd64.deb`。在 Linux x86_64 上本地编译；在其他系统上通过 Docker 编译 `linux/amd64` |

安装后会把 PicViewer 注册为可打开它支持的全部格式：JPEG、PNG、GIF、WebP、BMP、TIFF、ICO、TGA、QOI、PNM、HDR、OpenEXR、DDS、Farbfeld 和 AVIF。在 Ubuntu 上执行 `sudo apt install ./dist/picviewer_<版本>_amd64.deb` 时，会刷新桌面和 MIME 数据库。在 macOS 上，把 `PicViewer.app` 拷到“应用程序”并打开一次后，访达的“打开方式”里就会出现它。系统默认的图片查看器仍是“预览”，除非你自己改掉。

在 macOS 上，从浏览器下载的应用会被标上隔离属性。如果系统提示应用已损坏或无法打开，执行下面的命令去掉隔离属性，然后再打开：

```bash
xattr -dr com.apple.quarantine /Applications/PicViewer.app
```

如果 `PicViewer.app` 不在「应用程序」里，把路径换成它的实际位置。

没有 Windows 安装包脚本。在 Windows 上执行 `cargo build --release`，然后运行 `target/release/picviewer`。

## 开发

```bash
cargo test
cargo build --release
```

## 许可证

[MIT](LICENSE)。可以自由使用、修改和分发，包括用于商业产品，只需在副本中保留版权声明和许可证文本。
