# Atmosphere Desktop

Windows 10 / 11 x64 的写实动态桌面壁纸。内置山谷林海、灯塔海岸、雪山草甸三套场景，目标是单文件运行、真实天气与昼夜变化、按显示器冻结最后一帧。

**当前源码版本 · v0.5.2**。内置山谷林海（默认）、灯塔海岸和雪山草甸，六页原生设置、格式 1/2/3/4/5 场景包、真实多厚度积融雪与独立天气光照、单文件运行及一键更新。灯塔海岸为首套完全使用 Blender 原生 3D 精准建模制作的场景；其固定相机、建筑/海岸几何和真实材质随光照、季节、积雪变化保持构图一致。单屏实测与支持边界见[验证记录](docs/validation.md)。从[私有发布页](https://github.com/VirgoooooX/Atmosphere-Desktop/releases/latest)下载 Windows x64 单文件程序和 SHA-256 校验文件。

双击下载的 EXE 即可挂载。默认仅当前台应用窗口遮挡该屏时停在最后一帧。点击桌面即可恢复播放，桌面右键菜单和刷新不暂停动画。左键点击托盘中的 Atmosphere 图标或再次运行打开设置。右键可切换始终播放、暂停和退出。关闭设置只停止预览。手动暂停30秒、锁屏/息屏60秒或前台窗口持续遮挡120秒且无活动预览/加载时，可释放大部分场景纹理，保留最后一帧；恢复时后台解码与逐层上传，完整就绪后继续播放。默认离线，搜索城市会将输入的名称发给 Open-Meteo，选中城市后使用经纬度和时区获取预报。选择离线模拟会清除所选城市及天气缓存。

## 软件更新

v0.2.0 起，设置 → **性能与常规 → 软件更新**（也可从托盘右键菜单进入）支持检查和一键更新。启动约 6 秒后自动检查，并每 24 小时检查一次；失败后约 1 小时再试，不影响离线壁纸，也可关闭「自动检查新版本」。只有 GitHub 正式版、较高的稳定版本号、匹配 Windows x64 资产及完整 SHA-256 元数据才会出现「立即更新」。下载完成并通过 SHA-256 和版本检查后，程序退出、同目录替换并重新挂载壁纸；新版无法完成首帧就恢复旧 EXE。无需管理员权限（EXE 须放在普通用户可写目录）。配置、收藏与本地场景所在的 %LOCALAPPDATA%/Atmosphere 不迁移、不清空。

当前仓库仍为**私有**。程序不包含令牌或 GitHub 登录服务；需要系统已安装 [GitHub CLI](https://cli.github.com/)（标准 Program Files 或用户安装路径）并已运行 `gh auth login`、拥有该仓库的读取权限。如果未来仓库公开，会自动直接使用 HTTPS、无需 CLI。发布文件目前没有 Authenticode 代码签名，信任模型是验证 GitHub HTTPS 发布元数据中资产的 SHA-256 digest、同一 Release 的 .sha256 校验文件和实际 PE x64 内容；不声称提供代码签名认证。v0.1.0 尚无更新器，首次升级须获取 v0.2.0 EXE 替换旧文件；之后才可一键升级。

## 使用本地场景包

在「我的壁纸」或「壁纸库」切换、预览并应用场景。场景异步加载期间保留当前画面，完整预览就绪后再应用；同设备复用预览纹理。见[切换性能专项](docs/scene-switch-performance.md)。复制模式会应用到全部显示器，单屏设置请先在「显示器与播放」切换到独立配置并选择目标屏幕。

- 壁纸库始终包含山谷林海、灯塔海岸、雪山草甸，开箱即用，不依赖本地导入文件、网络或 Blender。山谷林海仍为默认。
- 点「导入场景包」选择 .atmos，检查动态预览，再应用或取消。外部非内置 ID 可更新或手动降级；内置同 ID 等于/低于有效内置或本地更新版本时不重复导入，较新的独立本地更新可替代内置渲染但不删除内置资源。
- 「移除场景包」仅列可移除的外部场景或有效较新本地更新，不能删除任何内置资源；移除本地更新则同 ID 回退内置版本，移除纯外部场景才回到内置山谷林海。保留天气、时间和其他设置。
- 设置、收藏、缓存和外部安装副本位于 %LOCALAPPDATA%/Atmosphere；内置场景直接从 EXE 按需解码，同 ID 旧副本不参与重复枚举；损坏本地更新回到同名内置，缺失外部包回到山谷林海。内置压缩包按需解码，不同时常驻所有场景 GPU 纹理。

## 项目目录

- `assets/Atmosphere.ico`：运行时应用图标；`assets/scenes/`：3个正式内置场景包及山谷林海独立天空遮罩源。
- `scene-sources/<场景ID>/`：本机持久 Blender 母工程、最终4K原稿、遮罩、深度、许可与复现证据（Git忽略，不依赖 .run）。
- `scripts/scenes/<场景ID>/`：可复用重建入口；`docs/brand/`：品牌设计源。
- `.run/`：临时渲染/实验/验证目录；`target/`：构建产物。清理前按场景开发指南核查唯一源、程序使用路径、独立复包与未提交改动，不盲删。

## 项目文档

| 从这里开始 | 用途 |
|---|---|
| [当前开发计划](docs/plan.md) | 精简后的首版范围、场景包、播放规则、P0～P4 和验收清单 |
| [场景开发与验收指南](docs/scene-development.md) | 原生4K、3D材质、季节天气、积融雪、遮罩、包与验收规范 |
| [Blender 场景建模与制作指南](docs/blender-scene-modeling.md) | 从参考构图、专业案例、真实资产与尺度，到三维母工程、光照和分阶段验收 |
| [灯塔海岸源文件与复现](scripts/scenes/lighthouse-coast/README.md) | 真实 Blender 工程、18张图、可重现打包及资产许可 |
| [雪山草甸源文件与复现](scripts/scenes/alpine-meadow/README.md) | R31 固定机位、18张4K、四真实深度锚、复包和许可 |
| [运行时性能专项](docs/runtime-performance.md) | GPU 零权重采样、长暂停资源释放及恢复 |
| [长期产品路线图](docs/roadmap.md) | 已纳入规划的插件与 SDK、创意工坊、官网与商业化、可视化特效编辑器，以及何时试验 |
| [讨论备忘](docs/discussion.md) | 选择原生桌面、离线制图和写实分层的理由，以及备选方案 |
| [原始详细计划](docs/archive/2026-12-24-original-plan.md) | 保留原 P0～P9、设置参数和早期性能目标，供查阅 |
| [品牌素材](docs/brand/README.md) | 应用图标、标志、配色与离线预览 |
| [项目档案](docs/project-log.md) | 已完成和已验证的事项 |

近期工作看当前计划，后续方向看长期路线图。历史文档不覆盖这两份文件。相邻的 Atmosphere Web 项目继续独立维护和制图。

## Windows 本地开发

使用 PowerShell 7.4+、Rust stable x64 MSVC 和 Windows C++ 构建工具及 Windows SDK（x64 rc.exe 和 fxc.exe，可用 FXC 指定后者）。在仓库根目录运行。

```powershell
./scripts/check.ps1
./target/release/Atmosphere.exe --version
./scripts/dev-start.ps1
./scripts/dev-stop.ps1
```

检查脚本运行 Cargo 测试、锁定依赖的 Release 构建和可执行文件版本校验。开发脚本后台启动本项目的调试进程，状态在 `.run/desktop.json`，日志在 `.run/logs/`。开发进程会挂载壁纸。调试构建解码较慢，日常试用以 `target/release/Atmosphere.exe` 为准。先从托盘退出已有实例再替换运行中的 EXE。重复启动只会唤起已有实例，`.run/` 中的临时构建不随常规检查更新。

## 版本与分发

[首个正式版 v0.1.0](https://github.com/VirgoooooX/Atmosphere-Desktop/releases/tag/v0.1.0) 已在私有仓库发布。[发布记录](docs/validation.md)列出构建来源、校验值及实测范围。

唯一版本源为 [Cargo.toml](Cargo.toml) 的 `package.version`。干净的 `main` 分支可执行 `./scripts/release.ps1 patch -DryRun` 预览，也支持 `minor`、`major` 或明确的新 SemVer。移除 `-DryRun` 会更新清单、锁文件和变更日志，通过检查后生成本地发布提交及附注标签，不会推送。

发布时先推送 `main`，再单独推送本次正式标签。以下命令在发布脚本完成、当前提交仍是发布提交时执行。只推送分支不会触发发布。

```powershell
$tag = 'v' + (cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json).packages[0].version
if ((git tag --points-at HEAD --list $tag) -cne $tag) { throw '请先核对发布提交和标签' }
git push origin main
if ($LASTEXITCODE -ne 0) { throw 'main 推送失败' }
git push origin "refs/tags/$tag"
if ($LASTEXITCODE -ne 0) { throw '标签推送失败' }
```

在 [Actions](https://github.com/VirgoooooX/Atmosphere-Desktop/actions/workflows/release.yml) 确认本次标签与提交对应的运行，等待发布步骤成功。若没有运行记录，先核对远端标签和工作流状态。已有失败记录时查看对应步骤日志，不移动正式标签。

推送 `v<版本>` 标签后，[Windows 发布工作流](.github/workflows/release.yml) 按配置核对版本和对应变更日志，构建 `Atmosphere-v<版本>-windows-x64.exe` 并附 SHA-256。闭源工程只在私有环境维护源代码，分享时仅提供选定二进制及校验值。

仅验证自动构建时可使用 `v<版本>-verify` 标签。它执行同一套版本检查、测试和打包，跳过发布。验证后清理测试标签，避免干扰后续变更日志。

## v0.4.1：统一真实空间粒子

灯塔海岸素材包 v4 / format5，原18张4K图、三遮罩不变，新增无雪/25%/50%/100%真实几何锚。固定、实时、流转、随机共用轻量世界坐标粒子、相机投影、深度比较和可靠表面接触；有积雪时不再全局退出真实深度。旧包及损坏的可选附件保持安全降级。山林旧2D素材尚无真实几何，不伪称米制碰撞。软件版本为0.4.1；既有v0.4.0发布记录保持不变。[真实深度粒子与格式4/5规范](docs/depth-particles.md) · [验证记录](docs/validation.md)。
