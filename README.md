# Atmosphere Desktop

Windows 10 / 11 x64 的写实动态桌面壁纸。首个场景为山林四季，目标是单文件运行、真实天气与昼夜变化、按显示器冻结最后一帧。

**当前状态：工程初始化。** 现有 Rust 入口仅显示版本或提供开发进程启停自检，不修改桌面。下一项是 P0 桌面挂载和冻结实测。尚无可供用户使用的壁纸发行版。

## 项目文档

| 从这里开始 | 用途 |
|---|---|
| [当前开发计划](docs/plan.md) | 精简后的首版范围、场景包、播放规则、P0～P4 和验收清单 |
| [长期产品路线图](docs/roadmap.md) | 已纳入规划的插件与 SDK、创意工坊、官网与商业化、可视化特效编辑器，以及何时试验 |
| [讨论备忘](docs/discussion.md) | 选择原生桌面、离线制图和写实分层的理由，以及备选方案 |
| [原始详细计划](docs/archive/2026-12-24-original-plan.md) | 保留原 P0～P9、设置参数和早期性能目标，供查阅 |
| [项目档案](docs/project-log.md) | 已完成和已验证的事项 |

近期工作看当前计划，后续方向看长期路线图。历史文档不覆盖这两份文件。相邻的 Atmosphere Web 项目继续独立维护和制图。

## Windows 本地开发

使用 PowerShell 7.4+、Rust stable x64 MSVC 和 Windows C++ 构建工具。在仓库根目录运行。

```powershell
./scripts/check.ps1
./target/release/Atmosphere.exe --version
./scripts/dev-start.ps1
./scripts/dev-stop.ps1
```

检查脚本运行 Cargo 测试、锁定依赖的 Release 构建和可执行文件版本校验。开发脚本后台启动本项目的调试进程，状态在 `.run/desktop.json`，日志在 `.run/logs/`。当前阶段只等待停止指令，无需浏览器或端口。

## 版本与分发

唯一版本源为 [Cargo.toml](Cargo.toml) 的 `package.version`。干净的 `main` 分支可执行 `./scripts/release.ps1 patch -DryRun` 预览，也支持 `minor`、`major` 或明确的新 SemVer。移除 `-DryRun` 会更新清单、锁文件和变更日志，通过检查后生成本地发布提交及附注标签，不会推送。

将来经授权推送 `v*` 标签后，[Windows 发布工作流](.github/workflows/release.yml) 将核对版本和对应变更日志，构建 `Atmosphere-v<版本>-windows-x64.exe` 并附 SHA-256。闭源工程只在私有环境维护源代码，分享时仅提供选定二进制及校验值。
