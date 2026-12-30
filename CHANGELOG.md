## v1.0.0 · 2026-12-30

- feat(ui): 重构 Windows 11 Fluent 2 设置界面（WebView2 + 单实时预览工作台、冷启动加速与自由缩放记忆） (dc274a9)
- chore(scenes): 适配整理后的灯塔海岸 Blender 源文件与锚点路径 (82e5710)
- feat(fx): 升级夜景、大气光照、雨雪花叶、水面涟漪与玻璃水斑水珠效果 (bac23df)

## v0.8.6 · 2026-12-29

- 晴天稳定 5 秒后定格浮尘和薄雾，光照或天气变化时恢复播放。按需加载并压缩纹理，降低内存和显存占用，修复雨停黑屏和预览错位。 (d890b8d)

## v0.8.5 · 2026-12-29

- feat(sky): upgrade clouds to 7-octave Perlin dome with directional self-shadowing (347e219)

## v0.8.4 · 2026-12-29

- fix: use dedicated command ID 37 for wallpaper library refresh button (81014a6)
- feat(scenes): upgrade alpine-meadow to v4 (R34) with 21:9 framing and seasonal mountain snowlines (13fa5da)
- docs: record automated cross-repo public release configuration (03d1445)
- docs: sync README, dev guide, archive log, and release docs with v0.8.3 public distribution (3cb85bf)

## v0.8.3 · 2026-12-29

- fix: poll catalog/download in main loop and switch distribution to public releases repo (2735117)

## v0.8.2 · 2026-12-29

- fix: decode preview covers, add library refresh button and private-repo gh fallback (4ed4d82)
- docs: add real desktop icon and taskbar rain/snow interaction GIFs (c2c1c8a)
- docs: add real D3D11 weather particle GIFs and multi-scene timelapse showcase (552725d)
- docs: replace WIP alpine-meadow showcase with lighthouse-coast (663ad76)
- docs: add Forbidden City Corner Tower showcase and animated timelapse GIF (a21ac9c)
- docs: redesign promotional README with brand assets and 4K scene showcase (2b49b79)

## v0.8.1 · 2026-12-29

- feat: update installer via silent setup and portable via zip, drop bare exe asset (7feba61)

## v0.8.0 · 2026-12-29

- feat: slim builtin binary, add online official scene downloads, and ship installer/portable builds (7338ce9)
- feat: align wallpaper framing with Windows Fill crop logic (d4ee6bd)
- Record v0.7.0 official release verification (06e10d1)
- docs: 记录场景地点与持续冷暖冻融规范、原生回归及旧包兼容 (ba8731b)
- feat: 支持场景天气地点自动跟随、手动覆盖与 Format6 独立冻融状态 (241e75a)
- 记录 v0.6.1 正式包校验及旧版更新器下载测试 (626eab3)

## v0.7.0 · 2026-12-29

- docs: 记录场景地点与持续冷暖冻融规范、原生回归及旧包兼容 (ba8731b)
- feat: 支持场景天气地点自动跟随、手动覆盖与 Format6 独立冻融状态 (241e75a)
- 记录 v0.6.1 正式包校验及旧版更新器下载测试 (626eab3)

## v0.6.1 · 2026-12-27

- 长暂停释放图形设备，同场景多屏共享纹理，优化场景加载、桌面重建和设置刷新，支持分别开关图标和任务栏天气 (4df585c)

## v0.6.0 · 2026-12-27

- feat: 桌面图标支持局部雨滴飞溅、渐进积融雪与霜露，跟随图标移动和缩放，可在托盘单独关闭。底部任务栏承接近景雨雪和花叶，侧边任务栏改用屏幕底边 (8e64e4d)

## v0.5.3 · 2026-12-27

- 山谷林海新增薄雪和中雪。晴天、阴天、夜景各有无雪、薄雪、中雪、厚雪四张 4K 底图，夜间保留原有山林底色并提亮树冠积雪。
- 三套内置壁纸继续根据天气计算积雪量，跨档时用 2 秒渐变切换。雪量在临界值附近波动时保持当前画面，避免来回跳变。
- 灯塔海岸和雪山草甸的粒子遮挡与地面雪景同步过渡。山谷林海保留二维粒子效果。
- 更新使用说明、场景制作指南和历史验收记录。

## v0.5.2 · 2026-12-26

- 改善真深度场景的近中远粒子层次，按真实可见实体距离校准远端发射空间，适量增加独立中远层花叶雨雪；保留原前景粒子、自然大小及透明度、真实遮挡/碰撞、旧二维场景。
- 跳过 GPU 像素着色器中权重为零的纹理采样及无效光学计算，旧场景完全混合时使用原完整着色器，不降低图像质量、分辨率或粒子效果。
- 长时间暂停时释放大部分场景纹理与深度资源，保留最后一帧和天气状态；恢复共享现有异步加载机制，完整后继续渲染，避免闪黑和模拟快进。
- 保留三套内置场景、原生设置、异步切换、真实深度和更新机制。

## v0.5.1 · 2026-12-26

- 优化壁纸库三套原生 4K 场景切换：后台有界并行解码，UI 线程逐层提交 GPU 纹理，加载期间继续显示原壁纸，避免数秒界面卡顿。
- 同设备应用直接复用已完成的预览纹理，不再重复解码；多设备全部就绪后原子提交，保持现有背景冻结与天气/真实粒子深度。
- 支持快速改选、取消与失败安全回退；不降低图像画质，不常驻三套场景纹理。保留原场景、设置及更新机制。

## v0.5.0 · 2026-12-26

- 新增第三套内置雪山草甸，真实 Blender 固定机位原生4K、18背景、独立四季/天气与四档雪深；修正全季林冠、实际挂雪、统一冬季枯草反射和透射，四真实深度锚和天空遮罩。
- 山林更名山谷林海，保持选取ID及原七图，包含用户优化的天空遮罩；灯塔海岸不变。内置资源统一到 assets/scenes/，已有外部同ID旧包无需再导入或删除。
- 设置页面采用本地新版设计：壁纸库与快速切换、动态预览与应用、明确手动时刻和天气覆盖、显示器与预览尺寸交互、品牌图标和原生绘制。
- 通用真实粒子尺度按实际可见前景和远景比例稳健估计，稀疏真实地面可形成流萤活动区域；保持既有二维包、遮挡、暂停与更新功能。
- 完善场景开发、Blender建模、来源归档与清理指南。

## v0.4.1 · 2026-12-26

- 修正固定冬日飘雪积雪状态下真深度被完全禁用；灯塔 v4 / format5 四真实积雪锚，所有模式按场景/积雪真实几何启用。
- 雨雪花叶共用轻量世界坐标运动、场景相机投影和语义表面接触；自然落地、短停或沿真实斜面滑落，水面结束/短浮，保留原视觉与粒子预算。
- 附件相邻雪态独立遮挡混合与共同真实支持，场景尺度适配、跨包状态清理、旧包兼容。真实Blender辅助深度通用导出工具和源档案复包验证更新。
- 流萤低空自由飞行、日间微尘使用同源真实深度遮挡；雨滴真实接触水面后产生有限短时涟漪，旧二维场景保持原效果。天空、天体、云彩和彩虹继续使用原天空遮罩，玻璃雨滴独立。

## v0.4.0 · 2026-12-26

- 正式加入可选 format4 真实深度粒子与有限表面接触，灯塔场景 v3 保留原 4K 色图和遮罩，附真实无雪 R16+语义。
- 近中远粒子均衡、真实透视与原始秋叶随机尺寸/透明度；积雪覆盖时独立视觉雪均衡，不误用无雪深度；旧及不合法附件安全回退。
- 更新场景源档案、重建脚本和真实深度开发/验收规范。统一软件版本、Windows 文件版本资源及更新检查版本。

## v0.3.0 · 2026-12-25

- 新增内置灯塔海岸场景、真实分层积融雪与双内置场景管理 (bc53ffd)

## v0.2.1 · 2026-12-25

- 新增 Windows 主题色联动，跟随主屏场景动态取色，可在「性能与常规」中关闭，关闭或退出时恢复原色 (b2585f2)

## v0.2.0 · 2026-12-25

- 更新内置山林 v3：同一高清母图制作春夏秋冬、厚雪、阴天薄雾与晴夜七层 4K 素材；保留原生整体雪融、光照与最后一帧冻结。
- 新增原生软件更新：启动后及每日检查 GitHub 正式版，设置与托盘支持一键下载、SHA-256 双重校验、自动重启；失败恢复旧版，保留设置与外部场景。
- 私有仓库通过已授权 GitHub CLI；不内置令牌。现有 v0.1.0 用户首次需下载新 EXE，之后支持一键更新。
- 改善发布验收：原子替换、失败回滚、真实发布校验值和 4K 场景加载通过 Windows 本地验收。

## v0.1.0 · 2026-12-25

Atmosphere Desktop 首个正式版本，适用于 Windows 10 / 11 x64。下载 EXE 后直接运行，单击托盘图标打开设置，右键可暂停或退出。

- 内置山林四季、昼夜光照、14 种天气和 20 个精选预设。
- 玻璃水珠随雨量变化，滑落时留下细小尾珠。雪花分远、中、近三层，山林积雪和融雪采用整体渐变。
- 支持离线模拟和按城市同步天气，默认离线。
- 支持逐屏暂停、独立显示器配置、动态预览、收藏和本地场景包管理。

本版已在 Windows 11 单屏环境验证。Windows 10、混合 DPI 双屏及真实休眠恢复仍待实机验证。
