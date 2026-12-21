# PicViewer

基于 Rust 的跨平台图片查看器。打开文件夹中的一张图片后，会把同目录下的其他图片加载到底部缩略图，可用鼠标点选或切换上一张 / 下一张。

## 功能

- 打开并按窗口适应显示常见图片
- 自动扫描同目录图片，生成底部缩略图
- 点击缩略图，或使用「上一张 / 下一张」切换
- 键盘：左右方向键或空格切换，Esc 退出
- 支持命令行传入图片路径，也可在窗口里用文件对话框打开

## 支持格式

JPEG、PNG、GIF（第一帧）、WebP、BMP、TIFF、ICO、TGA、QOI、PNM、HDR、OpenEXR、DDS、Farbfeld、AVIF。

## 构建与运行

需要 [Rust](https://www.rust-lang.org/) 1.95 或更高版本。

```bash
cargo run
cargo run -- /path/to/photo.jpg
```

## 快捷键

| 按键 | 作用 |
| --- | --- |
| `←` / `↑` | 上一张 |
| `→` / `↓` / `空格` | 下一张 |
| `Esc` | 退出 |
