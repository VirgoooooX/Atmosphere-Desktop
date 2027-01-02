# 从源码构建 Atmosphere Desktop

在 Windows x64 上安装 Rust 稳定版（MSVC，支持 Edition 2024）、Visual Studio C++ 构建工具与 Windows SDK、Node.js LTS 和 PowerShell 7.4 或更高版本。运行设置面板需要 WebView2。打包安装程序还需 Inno Setup 6。

在仓库根目录打开 PowerShell 7，执行以下命令。

```powershell
./scripts/check.ps1
./target/release/Atmosphere.exe --version
```

脚本先构建前端和发行版，核对程序版本与 PE 资源版本，再准备测试素材并运行 Rust 测试。发行构建只嵌入官方目录和四张小预览。首次安装依赖和拉取缺失测试素材需要联网。测试通过 `scripts/prepare.ps1 -Tests` 从[官方场景](https://github.com/VirgoooooX/Atmosphere-Desktop/releases/tag/scenes)获取山谷林海、灯塔海岸和雪山草甸，按目录校验 SHA-256。若已有文件校验失败，请先将本地版本移出 `assets/scenes/` 再执行。场景成品和生成的 `ui/dist/` 不进入 Git。

## 开发与打包

- `./scripts/dev-start.ps1` 启动开发版，`./scripts/dev-stop.ps1` 停止该实例。
- 仅构建程序时先执行 `./scripts/prepare.ps1`，再执行 `cargo build --locked --release`。运行测试前给准备脚本加上 `-Tests`。修改界面后重新构建前端。依赖锁文件变化后在 `ui` 目录执行 `npm ci`。
- `./scripts/package-installer.ps1 -SkipBuild` 使用已通过检查的程序生成安装包、便携包与校验文件。
- `Atmosphere.exe --licenses` 输出第三方声明。联网和系统设置测试默认跳过。

## 发布

程序版本以 `Cargo.toml` 为准。维护者在干净的 `main` 上运行 `./scripts/release.ps1 patch -DryRun` 预览，再去掉预览参数，测试通过后推送提交和对应的 `v*` 标签。GitHub Actions 发布安装包、便携包和 SHA-256 文件。

场景使用独立的 `scenes` 标签。准备好成品、预览图和 `assets/scenes/official-catalog.json` 后，先执行 `./scripts/publish-scenes.ps1 -DryRun` 核对四个包、四张预览和一份清单。正式发布使用 GitHub CLI，场景与预览先于清单上传。验证旧版兼容性和下载链接后再发布程序。保留 v0.2.2 已引用的山谷林海 v5 文件与摘要。
