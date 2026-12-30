# 从源码构建 Atmosphere Desktop

在 Windows x64 上安装 Rust 稳定版（MSVC，支持 Edition 2024）、Visual Studio C++ 构建工具与 Windows SDK、Node.js LTS 和 PowerShell 7.4 或更高版本。运行设置面板需要 WebView2。打包安装程序还需 Inno Setup 6。

在仓库根目录打开 PowerShell 7，执行以下命令。

```powershell
./scripts/check.ps1
./target/release/Atmosphere.exe --version
```

脚本构建前端、运行 Rust 测试，再编译发布版并核对程序版本。首次运行需要联网。`scripts/prepare.ps1` 从[官方场景](https://github.com/VirgoooooX/Atmosphere-Desktop/releases/tag/scenes)下载内置的 `mountain.atmos`。加上 `-Tests` 时还会获取灯塔与草甸测试数据。所有场景包均校验 SHA-256。如已有文件校验失败，请先将本地版本移出 `assets/scenes/` 再执行。官方成品和生成的 `ui/dist/` 不进入 Git。

## 开发与打包

- `./scripts/dev-start.ps1` 启动开发版，`./scripts/dev-stop.ps1` 停止该实例。
- 直接运行 Cargo 前先执行 `./scripts/prepare.ps1 -Tests`。修改界面后重新构建前端。依赖锁文件变化后在 `ui` 目录执行 `npm ci`。
- `./scripts/package-installer.ps1 -SkipBuild` 使用已通过检查的程序生成安装包、便携包与校验文件。
- `Atmosphere.exe --licenses` 输出第三方声明。联网和系统设置测试默认跳过。

## 发布

程序版本以 `Cargo.toml` 为准。维护者在干净的 `main` 上运行 `./scripts/release.ps1 patch -DryRun` 预览，再去掉预览参数，测试通过后推送提交和对应的 `v*` 标签。GitHub Actions 发布安装包、便携包和 SHA-256 文件。

场景使用独立的 `scenes` 标签，更新场景不会改变程序的最新版本。维护者准备好本地成品、预览图和清单后，用 Python 3、GitHub CLI 和 `./scripts/publish-scenes.ps1` 发布。同步提交更新后的 `assets/scenes/official-catalog.json`。更换内置场景时同步维护构建脚本里的校验值。
