![GlassClip 炭黑主题下的剪贴板，青绿色光纹穿过 HyperGlass 玻璃层](docs/images/glassclip.webp)

# GlassClip

为 Windows 10 / 11 x64 设计的便携剪贴板管理器。按 <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>V</kbd> 找回曾经复制的文字、截图和文件内容，双击就能粘贴到刚才的窗口。历史保存在本机，重启后仍可搜索。

[快速开始](#快速开始) · [窗口材质](#窗口材质) · [使用指南](docs/guide.md) · [数据与隐私](#数据与隐私) · [从源码构建](#从源码构建)

## 快速开始

1. 从 **Releases** 下载 Windows x64 便携包（如 `GlassClip-1.3.1-Windows-x64.zip`），或[自行构建](#从源码构建)。解压到可写目录，运行 `GlassClip.exe`。如果缺少运行时，请安装 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。
2. 复制一段文字，再截一张图。GlassClip 从启动后的第一次复制开始记录，不会导入 Windows 已有的剪贴板历史。
3. 在编辑器里放好光标，按 <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>V</kbd> 呼出面板，双击刚才复制的文字。GlassClip 会切回编辑器并发送一次 <kbd>Ctrl</kbd> + <kbd>V</kbd>。

| 操作 | 用法 |
| --- | --- |
| 呼出或隐藏 | 按 `Ctrl + Alt + V` 切换显示和隐藏，可在设置中更换快捷键。单击托盘图标也能打开面板 |
| 搜索与筛选 | 按 `Ctrl + F` 搜正文或原文件名，按文本、图片、收藏筛选 |
| 只复制 | 单击条目，或用 `↑` / `↓` 选中后按 `Enter` |
| 直接粘贴 | 双击条目。若目标窗口无法接收模拟按键，切回后手动粘贴 |
| 暂停记录 | 点击左下角的「正在记录」。暂停仅在本次运行中有效 |

## 窗口材质

在 **设置 → 外观 → 窗口材质** 选择 HyperGlass 或亚克力。两种材质各自保留一组参数，切换时可以直接预览。「恢复默认」只重置当前材质，点击「保存设置」后生效。

### HyperGlass 实时桌面折射

把窗口拖过一张带线条的壁纸，留意窗口边缘。线条在边缘弯折，进入面板后逐渐变柔和。GlassClip 使用 [rf-glass](vendor/rf-glass/) 在本机处理窗口背后的桌面画面，隐藏时暂停绘制，保留渲染设备。1.3.1 再次唤出时会请求新画面，省去每次重建引擎的开销。

![同一段光纹在三组参数下的局部对比。左图关闭折射，中图增加折射，右图再提高磨砂度](docs/images/refraction.webp)

三张图截取了同一位置的玻璃底层，饱和度均为 58%。从左到中只增加折射度，从中到右只增加磨砂度。你可以在 **设置 → 外观** 拖动滑块实时预览，然后点击「保存设置」。

| 参数 | 默认值 | 调高后的效果 |
| --- | ---: | --- |
| 磨砂度 | 58% | 柔化背景细节，让文字更容易辨认 |
| 折射度 | 58% | 加大窗口边缘的弯折幅度 |
| 饱和度 | 44% | 增强透过玻璃的背景色彩 |

### 亚克力

亚克力使用 Windows 原生模糊，无需采集桌面。拖动**透明度**改变底色透光程度，用**色调**选择颜色，再用**饱和度**调整浓淡。初始值分别为 54%、160° 和 14%。将饱和度调到 0% 可得到中性灰。系统关闭透明效果时，背景可能呈现为实色。

![左侧为炭黑主题的历史列表，右侧为浅色主题的外观设置和三个玻璃滑块](docs/images/interface.webp)

*默认使用 HyperGlass 和炭黑主题，也可以切换为浅色或跟随 Windows。以上图片使用示例数据、项目界面和玻璃引擎离屏渲染。封面将玻璃层向两侧展开，方便观察折射细节。*

## 文件与历史

- **复制文件就能取用内容。** 在资源管理器里同时复制 `流光.avif` 和 `theme.json`，历史里会分别出现图片和 JSON 源码。原文件名可以搜索，仍可在资源管理器里正常粘贴文件。
- **按需限制导入。** 支持 PNG、JPG、AVIF、WebP 等图片，以及 TXT、Markdown、HTML、JSON 和常见代码文件。图片与文档可分别关闭。文档默认每个最多 2 MB，可设为 0.1–16 MB，超限只跳过该文件。
- **按条数或天数清理。** 默认保留最近 200 条，可改为 1–10,000 条或 1–3,650 天。重复内容移到最前。**收藏也会按规则清理**，重要内容请另存。
- **记住工作习惯。** 窗口宽高自动保存，支持置顶。开启「开机静默启动」后，登录 Windows 时只在托盘运行。

## 数据与隐私

历史与设置存放在程序旁的 `data/history.db`。文本、图片、文件名、预览与缩略图由 Windows DPAPI 按当前用户加密。时间、尺寸、字数、收藏状态和设置等元数据未加密。同一账户下运行的程序仍可能解密内容。

> [!IMPORTANT]
> 便携程序可以移动，加密历史通常只能在原电脑和原 Windows 账户下读取。升级前请退出程序并备份整个目录，保留 `data`。复制密码、密钥或验证码前，建议先暂停记录。

玻璃渲染使用的桌面画面不会保存、上传或加入历史。部分系统在截图、录屏或共享屏幕时会隐藏 GlassClip。若渲染暂不可用，面板会显示可读的底色，下次打开时重试。

查看[完整使用指南](docs/guide.md)，了解文件格式、快捷键冲突。

## 🎉同类轻量级Rust重写软件（完善中）
- 🌟 [GlassImage](https://github.com/Evelynn226/GlassImage) 全能图片查看器
- 🌟 [GlassReader](https://github.com/Evelynn226/GlassReader) PDF、MD、EPUB三合一阅读器
- 🌟 [GlassPlayer](https://github.com/Evelynn226/GlassPlayer) 现代视频播放器
- [GlassClip](https://github.com/Evelynn226/GlassClip) 剪贴板 
- [GlassZip](https://github.com/Evelynn226/GlassZip) 解压缩软件 
- [GlassPulse](https://github.com/Evelynn226/GlassPulse) 性能监控浮窗
- [GlassNote](https://github.com/Evelynn226/GlassNote) 文本代码编辑器

## 从源码构建

在 Windows x64 上准备 Rust 1.98 或更新版本的 MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。在仓库根目录运行 PowerShell 命令。

```powershell
.\build.ps1
```

脚本会执行 Rust 测试并生成 `target\release\GlassClip.exe`。构建 AVIF 支持需要 NASM，脚本会在本机缺少 NASM 时下载固定版本并校验 SHA-256。已安装 Node.js 时可另运行 `node --test tests/card-click.cjs` 检查界面交互。

Rust 负责[窗口与系统集成](src/native.rs)、[剪贴板监听](src/worker.rs)和[本地存储](src/store.rs)。[前端资源](ui/)通过 Wry 和 WebView2 显示，随程序一起编译进 EXE。

## 致谢

Windows 亚克力效果通过 [window-vibrancy](https://github.com/tauri-apps/window-vibrancy) 接入。

HyperGlass 使用 [RustyFiles 的 rf-glass 引擎](https://github.com/gelenmedya/rustyfiles/tree/ef1bb6a6e28c8a36db47745cf823df3bd2cbafc5/crates/rf-glass)。该组件采用 [MIT 许可证](vendor/rf-glass/LICENSE)。[玻璃着色器](vendor/rf-glass/src/glass.hlsl)的光学模型参考了 Ivan Tomac 的 `tomacco/amazing-glass`。
