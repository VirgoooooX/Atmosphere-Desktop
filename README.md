<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logos/horizontal-reverse.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/brand/logos/horizontal-color.svg">
  <img alt="Atmosphere Desktop" src="docs/brand/logos/horizontal-color.svg" width="340">
</picture>

<h3>Windows 桌面的天气与昼夜模拟</h3>

<p>
  保留你喜欢的 Windows 壁纸，让光影与天气随时间变化。也可以下载四季动态场景或自己创作。<br>
  Rust + Direct3D 11 渲染桌面壁纸，使用 WebView2 显示设置面板。
</p>

<p>
  <a href="https://github.com/VirgoooooX/Atmosphere-Desktop/releases/latest">
    <img src="https://img.shields.io/github/v/release/VirgoooooX/Atmosphere-Desktop?label=Release&amp;color=5669F1&amp;style=flat-square" alt="最新版本">
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT%20(App)-3B82F6?style=flat-square&amp;labelColor=252634" alt="主程序 MIT 开源">
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20x64-252634?style=flat-square" alt="Windows 10/11 x64">
  <img src="https://img.shields.io/badge/Engine-Rust%20%C2%B7%20Direct3D%2011-BC96FB?style=flat-square&labelColor=252634" alt="Rust Direct3D 11">
  <img src="https://img.shields.io/badge/Visual-4K%20%C2%B7%20True%20Depth-ADC9FD?style=flat-square&labelColor=252634" alt="4K True Depth">
</p>

<p>
  <a href="https://github.com/VirgoooooX/Atmosphere-Desktop/releases/latest"><strong>⬇ 下载最新版</strong></a>
  &nbsp;·&nbsp;
  <a href="#跟随系统壁纸">跟随系统壁纸</a>
  &nbsp;·&nbsp;
  <a href="#-实机天气与粒子效果">天气与粒子</a>
  &nbsp;·&nbsp;
  <a href="#-核心特性">核心特性</a>
  &nbsp;·&nbsp;
  <a href="#-4k-场景画廊">4K 场景</a>
  &nbsp;·&nbsp;
  <a href="#-快速上手">快速上手</a>
  &nbsp;·&nbsp;
  <a href="#-开源说明与许可">开源说明</a>
  &nbsp;·&nbsp;
  <a href="CHANGELOG.md">更新日志</a>
  &nbsp;·&nbsp;
  <a href="#-文档导航">文档导航</a>
</p>

<br>

<img src="docs/media/showcase-forbidden-city.gif" alt="故宫角楼固定机位实景演进：盛夏活水、金秋晴日、薄雪初降、冻河厚雪、雪夜月色" width="100%">

<sub>「故宫角楼」固定机位实景演进 · 盛夏活水 → 金秋晴日 → 薄雪初降 → 冻河厚雪 → 雪夜月色</sub>

</div>

---

## 跟随系统壁纸

**从 v0.3.0 开始，装好就能在自己的 Windows 壁纸上看天气。** 无需导入照片或下载场景包。白天、黄昏和夜晚的光线随时间变化，雨雪会落在桌面图标和任务栏边缘。你仍然可以在 Windows 里换图，退出时会看到系统当前选用的桌面。

<table>
  <tr>
    <td width="50%"><img src="docs/media/onboarding-wallpaper.png" alt="首次启动时可使用自己的壁纸，或浏览四组官方场景" width="100%"></td>
    <td width="50%"><img src="docs/media/onboarding-effects.png" alt="预览当前壁纸，调整四个效果开关并选择天气城市" width="100%"></td>
  </tr>
  <tr>
    <td><strong>选择壁纸</strong> · 点击「设置效果」，或使用推荐设置直接开始。</td>
    <td><strong>选择氛围</strong> · 调整效果并选择城市。跳过城市可先用离线模拟。</td>
  </tr>
</table>

上图用项目中的故宫角楼静态图演示首次设置。实际使用时，左侧显示你当前的 Windows 壁纸。

| 想要的效果 | 在哪里调整 |
|---|---|
| 保持照片原色，只叠加天气 | 在「壁纸」中关闭「光影调色」。雨雪、水珠和闪电仍可见 |
| 给风景照加上云层与日月 | 开启「天空云层」。它作用于画面上部，默认关闭。想精确指定天空范围可在工坊添加遮罩 |
| 跟随本地天气 | 在「天气位置」搜索并选中城市。系统壁纸和没有地点的作品使用该城市，带地点的场景仍可跟随景点天气 |
| 在不同屏幕上使用不同来源 | 在「设置 → 显示器与播放」启用独立配置。例如主屏跟随系统，副屏显示官方场景 |

系统模式支持图片、纯色背景和幻灯片，按显示器处理填充、适应、拉伸、居中、平铺和跨区。暂不接入 Wallpaper Engine 等第三方动态壁纸。照片本身没有地形深度和四季素材，下面演示的水面涟漪、河面冻融和植被变化取决于具体场景。

## 🎞️ 实机天气与粒子效果

以下均为 **Direct3D 11 渲染引擎实机输出**，基于 Blender 导出的 16 位真实深度与语义遮罩（Format 5 / 6），粒子按真实物理距离分布并与场景几何自然遮挡、碰撞：

<table>
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="docs/media/weather-rain.gif" alt="实时降雨与玻璃水珠、海面涟漪" width="100%">
      <br>
      <strong>🌧️ 实时降雨 · 玻璃水珠与海面涟漪</strong>
      <br>
      <sub>镜头玻璃折射水珠滑落留尾，雨滴真实触及海面激起短时涟漪</sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="docs/media/weather-snow.gif" alt="冬日降雪与3D真深度雪花" width="100%">
      <br>
      <strong>❄️ 冬日飘雪 · 3D 真深度透视雪花</strong>
      <br>
      <sub>远、中、近三层透视分布，在灯塔、屋檐与礁石前后自然遮挡</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="docs/media/weather-spring.gif" alt="春日飞花与真实深度遮挡" width="100%">
      <br>
      <strong>🌸 春日飞花 · 微风飘落与空间层次</strong>
      <br>
      <sub>花瓣随风摇曳，结合场景真实深度在前景草坡与远景间自然穿行</sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="docs/media/weather-autumn.gif" alt="金秋落叶与斜面滑落" width="100%">
      <br>
      <strong>🍂 金秋落叶 · 物理接触与斜面滑落</strong>
      <br>
      <sub>秋叶随机尺度与姿态飘落，触及真实地表短暂停留或沿斜面滑落</sub>
    </td>
  </tr>
</table>

### 🫧 桌面图标、任务栏与粒子深度交互

<table>
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="docs/media/desktop-rain-interaction.gif" alt="桌面图标雨滴飞溅与任务栏底部溅水实拍" width="100%">
      <br>
      <strong>💧 桌面图标 & 任务栏雨滴飞溅（实机录屏）</strong>
      <br>
      <sub>雨滴命中桌面图标边缘与底部任务栏顶边产生实时飞溅，叠加玻璃折射水珠与护城河水波</sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="docs/media/desktop-snow-interaction.gif" alt="桌面图标渐进积雪与任务栏雪堆延时实拍" width="100%">
      <br>
      <strong>☃️ 桌面图标 & 任务栏渐进积雪（4× 延时实拍）</strong>
      <br>
      <sub>随降雪持续在桌面图标顶部与任务栏边缘自然堆叠起立体雪檐，并实时跟随图标移动与缩放</sub>
    </td>
  </tr>
</table>

| 交互维度 | 实机表现与机制 |
|---|---|
| **桌面图标天气** | 雨滴命中桌面图标边缘产生局部飞溅；降雪与低温时在图标顶部渐进堆积、融化积雪与霜露，并实时跟随图标拖动与缩放（可在设置或托盘独立开关） |
| **任务栏天气** | 底部任务栏顶边真实承接近景雨滴飞溅、雪花堆积与花叶飘落；当任务栏位于屏幕左右侧时，落点自动切换至屏幕底边（支持独立开关） |
| **真实 3D 深度与语义接触** | 基于 16-bit 真实深度与语义遮罩，区分天空、建筑、植被、地表与水面；流萤在低空自由飞行、日间微尘受真实遮挡、雨滴触水激起涟漪 |
| **原生系统融合** | 跟随主屏光影动态联动 **Windows 主题色**（关闭或退出自动恢复）；按显示器独立监测前景遮挡并暂停冻结最后一帧，长暂停自动释放纹理与 GPU 设备 |

---

## ✨ 核心特性

<table>
  <tr>
    <td width="50%" valign="top">
      <h4>🌦️ 四季、昼夜与四档真实积雪</h4>
      <p>官方场景由多层 4K 底图驱动，覆盖春夏秋冬、晴阴雾夜与<strong>无 / 薄 / 中 / 厚四档真实积雪</strong>。积雪几何与光照、天气独立演进，跨档平滑过渡，不靠简单滤镜或贴图漂白。</p>
    </td>
    <td width="50%" valign="top">
      <h4>🧊 真实 3D 深度粒子与物理接触</h4>
      <p>支持基于 Blender 导出的 16 位真实深度与语义遮罩（Format 5 / 6）。雨雪、花叶、微尘与流萤按远中近真实透视分布，在山脊、建筑与林冠间自然遮挡，沿斜面滑落，雨滴触水激起细腻涟漪。</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h4>🫧 桌面图标与任务栏天气交互</h4>
      <p>雨滴会在桌面图标边缘飞溅，雪花与霜露在图标顶部渐进堆积与融化，并随图标拖动与缩放实时跟随；底部任务栏边缘真实承接近景雨雪与花叶（侧边任务栏自动切换至屏幕底边），两项均可独立开关。</p>
    </td>
    <td width="50%" valign="top">
      <h4>🌍 实时天气与场景地点自动跟随</h4>
      <p>系统壁纸可以跟随你选择的城市，官方场景可使用景点当地天气。支持指定统一城市，也可完全离线模拟。内置 <strong>20 组精选环境预设</strong>，支持实时同步、四季流转、固定场景与完全随机。</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h4>⚡ 极致克制的原生渲染与低开销</h4>
      <p>壁纸由 Rust、Win32 与 Direct3D 11 渲染。默认按显示器独立检测前景窗口遮挡并自动暂停，保留最后一帧；长暂停自动释放场景纹理与 GPU 设备，恢复时平滑衔接、不闪黑。</p>
    </td>
    <td width="50%" valign="top">
      <h4>🎨 Windows 原生生态深度融合</h4>
      <p>支持多屏统一或独立配置、开机自启与应用内更新。可以按主屏画面联动 <strong>Windows 系统主题色</strong>，全新安装默认关闭。</p>
    </td>
  </tr>
</table>

---

## 🏔️ 4K 场景画廊

**山谷林海、灯塔海岸、雪山草甸、故宫角楼**四组官方场景均可在「壁纸库」预览、按需下载、更新和移除，下载后会校验大小与 SHA-256。也可以手动导入本地 `.atmos` 场景包。移除正在使用的场景后，对应显示器回到系统壁纸。

<table>
  <tr>
    <td width="33.3%" align="center" valign="top">
      <img src="docs/media/showcase-mountain.gif" alt="山谷林海四季演进" width="100%">
      <br>
      <strong>山谷林海</strong> <code>mountain</code>
      <br>
      <sub>按需下载 · 18 层 4K 底图 · 四季晴阴雾夜与四档积雪</sub>
    </td>
    <td width="33.3%" align="center" valign="top">
      <img src="docs/media/showcase-lighthouse.gif" alt="灯塔海岸四季演进" width="100%">
      <br>
      <strong>灯塔海岸</strong> <code>lighthouse-coast</code>
      <br>
      <sub>一键在线下载 · Blender 原生 4K · 四真深度锚与海面涟漪</sub>
    </td>
    <td width="33.3%" align="center" valign="top">
      <img src="docs/media/scene-forbidden-city.webp" alt="故宫角楼" width="100%">
      <br>
      <strong>故宫角楼</strong> <code>forbidden-city-corner-tower</code>
      <br>
      <sub>一键在线下载 · Format 6 · 30 层 4K · 四真深度锚与活水 / 冻河</sub>
    </td>
  </tr>
</table>

> 另包含官方 4K 场景 **「雪山草甸」**（`alpine-meadow`，Blender 原生 4K · 四真深度锚与四季草坡林冠），同样可在「壁纸库」中一键免费下载。

### 🛠️ 自定义壁纸工坊

除官方场景外，你也可以用自己的照片制作同样会**随季节、昼夜与实时天气变化**的壁纸：进入「自定义壁纸」页点击「新建自定义壁纸」，选择一张本地图片（JPEG / PNG / WebP / BMP，自动校正 EXIF 方向，等比缩放至 4K 以内）作为主图，左侧 Direct3D 11 实时预览配合「实时试看环境」（光影时刻、季节、天气）边调边看，满意后应用到显示器。

| 能力 | 说明 |
|---|---|
| **多图层素材（全部可选）** | 「四季」春 / 秋 / 冬晴图；「天气与昼夜」通用与各季节的阴天、夜景及薄雾图；「积雪」薄 / 中 / 厚三档雪地及各自的阴天、夜景图；「天空区域」普通 / 雪态天空遮罩。附图自动等比居中裁切到主图尺寸，专属阴 / 夜景需先添加对应晴图，「图层来源与回退」页可查看每种环境实际使用的图层 |
| **季节切换策略** | 默认「渐进融合」让四季照片平滑过渡；四季照片构图差异较大时可切换为「离散切换」，并自定义春 / 夏 / 秋 / 冬的起始日期（默认 3/1、6/1、9/1、12/1） |
| **自定义壁纸效果** | 「原图光影调色」随昼夜与阴雨调整明暗和色温。单图可直接叠加天空与云层，添加天空遮罩后按遮罩限定范围 |
| **室外遮蔽与玻璃水珠** | 用「室外遮蔽遮罩」让雨雪只出现在窗外，用「玻璃水珠遮罩」限定水珠范围。白色表示允许显示，黑色或透明表示遮挡 |
| **作品管理** | 本机创建的作品集中展示，可随时继续编辑（保留原 ID，引用该作品的屏幕与收藏自动更新）、「另存为新作品」或导出为 `.atmos` 文件分享给他人 |

工坊使用 [Format 7 插槽规范](docs/scene-format-v7.md)。缺少可选图层时按规则回退。制作场景包时可参考[效果声明和遮罩规范](docs/scene-effects-contract.md)。

<details>
<summary>🖼️ 展开查看四季昼夜与活水 / 冻河细节对比</summary>

<br>

<div align="center">
  <img src="docs/media/showcase-forbidden-city-ice.webp" alt="故宫角楼活水与冻河厚雪对比" width="100%">
  <sub>「故宫角楼」Format 6 独立冻河能力 · 金秋活水倒影 vs 隆冬冻河厚雪</sub>
  <br><br>
  <img src="docs/media/showcase-lighthouse-seasons.webp" alt="灯塔海岸四季昼夜演进" width="100%">
  <sub>「灯塔海岸」同机位四季与雪夜 · 盛夏晴空 / 金秋海岸 / 厚雪冬日 / 雪夜月色</sub>
</div>

</details>

---

## 🚀 快速上手

### 系统要求

- **操作系统**：Windows 10 / 11 x64（Direct3D 11），设置面板需要 Microsoft Edge WebView2 运行时
- **实测说明**：当前主力实测环境为 Windows 11 单屏；Windows 10、物理多屏、混合 DPI 与系统休眠恢复持续完善中。

### 下载与安装

前往 **[Releases 页面](https://github.com/VirgoooooX/Atmosphere-Desktop/releases/latest)** 选择适合你的版本：

| 分发形式 | 文件名 | 适用场景 |
|---|---|---|
| **安装版（推荐）** | `Atmosphere-v*-windows-x64-setup.exe` | 自由选择安装盘符与目录、场景优先存放在安装目录下的 `scenes/`、支持应用内**静默自动更新** |
| **便携版** | `Atmosphere-v*-windows-x64-portable.zip` | 解压到可写目录，运行 `Atmosphere.exe`。首次使用时自动创建场景目录，支持应用内原地更新 |

<details>
<summary>🔐 可选：核对下载文件的 SHA-256 校验值</summary>

程序目前尚未进行 Authenticode 代码签名。下载时可同步获取同名 `.sha256` 校验文件，并在 PowerShell 中核对：

```powershell
Get-FileHash .\Atmosphere-v0.3.0-windows-x64-setup.exe -Algorithm SHA256
```

</details>

### 从 v0.2.2 升级

建议使用应用内更新，或用新版安装程序覆盖原目录。**原来使用山谷林海的用户可以继续用原场景。** 程序优先沿用已有场景包，再尝试从旧版程序中校验并恢复原包。你的各屏选择、收藏和天气设置会保留，已有有效配置的用户会跳过首次引导。

手动替换 EXE 可能失去本地恢复所需的旧文件。若当前屏幕缺少山谷林海，程序会临时显示系统壁纸并尝试补下载。离线时保留原选择，联网后可点击「山谷林海待恢复 · 重试」。如果期间已改选其他壁纸，下载完成不会切回旧场景。

### 首次使用

1. **首次启动**时选择「使用我的壁纸」，可直接使用推荐设置，也可调整光影、天空、桌面图标与任务栏效果。选择「探索官方场景」会先启用系统壁纸，下载后可预览，再决定是否应用。关闭引导不会提交选择。
2. **打开设置**时左键单击系统托盘图标，或再次启动程序。首次设置完成后，关闭窗口仅停止预览，桌面天气继续运行。未选择城市时，系统壁纸使用本地时间和离线模拟。
3. **快捷控制**：**右键单击**托盘图标，可随时暂停/继续、切换播放策略、单独开关「桌面图标天气」与「任务栏天气」、检查更新或退出程序。
4. **获取更多场景**：进入设置中的「壁纸库」，即可一键下载官方 4K 场景，或点击「导入壁纸」加载本地 `.atmos` 场景包。
5. **制作自己的壁纸**：切换到「自定义壁纸」页，选择一张本地照片作为主图，按需补充四季、阴夜、积雪与天空遮罩图层，在实时预览中确认效果后应用到显示器（详见 [自定义壁纸工坊](#️-自定义壁纸工坊)）。

---

## 🎛️ 设置面板一览

| 设置页 | 核心功能 |
|---|---|
| **壁纸** | 实时预览，调整光影、天空、运行模式、时刻、季节和可用的冻河效果。「壁纸库」中可选择系统壁纸，下载、导入或移除场景，管理收藏。「天气与精选」提供 20 组预设，「精细调整」可调节天气、时刻与日期 |
| **自定义壁纸** | 用本地照片创建支持四季、昼夜、天气与积雪的壁纸：实时预览、多图层素材、季节切换策略、作品编辑 / 另存 / 导出 `.atmos` |
| **天气位置** | 为系统壁纸选择备用城市，或给所有显示器指定同一城市。可查看实际天气来源、恢复跟随或清除备用城市 |
| **设置 · 显示器与播放** | 在多屏间复制或独立配置场景，选择前台窗口遮挡时「自动暂停」或「继续播放」 |
| **设置 · 性能与功耗** | 调节帧率上限与天气特效比例。比例只影响云雾细节，壁纸按屏幕原生分辨率显示。电池供电时自动限制帧率 |
| **设置 · 桌面交互与系统** | 独立开关「桌面图标天气」与「任务栏天气」，联动 Windows 主题色，开机自动启动 |
| **设置 · 关于** | 查看版本与目录信息，自动检查并静默安装软件更新 |

---

## ❓ 常见问题与细节说明

<details>
<summary><strong>为什么画面会自动暂停？长暂停时如何节省显存？</strong></summary>

默认策略仅监测前台应用窗口与各显示器的交集：窗口遮挡桌面时自动暂停并冻结最后一帧，点击桌面即刻恢复（桌面右键与刷新不会触发误暂停）。即使选择「遮挡时继续」，仍会服从手动暂停、锁屏与息屏。长时间暂停后，程序会自动释放场景纹理与图形设备以节省内存与显存；恢复时短暂保留原画面，待资源异步就绪后无缝继续。

</details>

<details>
<summary><strong>为什么 Windows 系统主题色变化了？</strong></summary>

全新安装默认关闭「联动 Windows 主题色」，升级时沿用已有设置。启用后会根据主屏当前光影动态取色。可在「设置 → 桌面交互与系统」中关闭，关闭或正常退出时程序会尝试恢复原先的主题色。

</details>

<details>
<summary><strong>数据保存位置与网络隐私</strong></summary>

- **场景包存储**：在线下载与手动导入的 `.atmos` 场景包优先存放在**程序/安装目录下的 `scenes\`**（目录不可写时自动回退到 `%LOCALAPPDATA%\Atmosphere\scenes\`），覆盖升级时完整保留。
- **配置与缓存**：用户设置、收藏、按地点隔离的天气缓存、冻河状态及在线清单缓存保存在 `%LOCALAPPDATA%\Atmosphere\`。
- **系统壁纸**仅供本机渲染与内存预览。程序不修改 Windows 壁纸设置，不保存额外的照片副本，不上传图片或文件路径。
- **天气接口**仅在启用在线天气或搜索城市时向 [Open-Meteo](https://open-meteo.com/) 发送查询地名或坐标，不读取设备 GPS。断网时使用有效缓存或离线模拟。

</details>

<details>
<summary><strong>软件更新机制</strong></summary>

程序默认在启动约 6 秒后及每 24 小时检查本仓库 [Atmosphere-Desktop](https://github.com/VirgoooooX/Atmosphere-Desktop/releases/latest) 的正式版更新（可在「设置 → 关于」关闭或手动检查）。发现新版后点击「立即更新」，程序会核对发布资产、SHA-256 校验值与版本号，并按当前形态自动执行更新：

- **安装版**（检测到同目录 `unins000.exe`）：自动下载 `-setup.exe`，后台静默覆盖安装并自动重启新版，保留 `scenes\` 且同步更新 Windows 应用列表版本号。
- **便携版**：自动下载 `-portable.zip`，提取其中的 `Atmosphere.exe` 完成原子替换与首帧确认，若新版首帧失败自动回滚。

</details>

---

## 🛠️ 技术栈与开发

- **核心语言与渲染**：Rust (Edition 2024) · Win32 API · Direct3D 11 · DirectWrite / Direct2D
- **设置界面**：Microsoft Edge WebView2 · React · TypeScript · Vite
- **场景与管线**：Blender 离线 4K 渲染 · 16-bit 深度与语义遮罩（`.atmos` 容器）· WebP 无损/高质解码
- **分发与工程**：Inno Setup 安装包 · Portable ZIP · GitHub Actions 自动构建与 SHA-256 校验

如需自行构建，可查看 [从源码构建、测试与发布](docs/development.md)。发行构建不需要完整场景包，测试时按需获取素材。

---

## 📚 文档导航

- [从源码构建、测试与发布](docs/development.md) · [更新日志](CHANGELOG.md)
- [场景格式及制作指南](docs/scene-development.md) · [Format7 插槽规范](docs/scene-format-v7.md) · [深度与粒子](docs/depth-particles.md) · [天气位置与冻河](docs/scene-weather-location-ice.md)
- [官方场景成品下载](https://github.com/VirgoooooX/Atmosphere-Desktop/releases/tag/scenes) · [通用深度导出工具](scripts/scenes/README.depth-authoring.zh-CN.md)

---

## 📜 开源说明与许可

Atmosphere Desktop 的公开源码与版本发布均托管在本仓库，**仅开源主程序包，官方场景包不开源**：

| 范围 | 状态 | 说明 |
|---|---|---|
| **主程序包** | **已开源（MIT）** | 桌面播放器与渲染引擎源码、HLSL 着色器、WebView2 设置界面、构建与打包脚本以及通用工具代码，均按 [MIT 许可证](LICENSE) 开源 |
| **官方场景包** | **不开源（仅发布成品）** | 官方 4K 场景的源文件（Blender 工程、模型、贴图、渲染中间产物等）不开源，仅在本仓库 [`scenes` Release](https://github.com/VirgoooooX/Atmosphere-Desktop/releases/tag/scenes) 发布 `.atmos` 成品场景包与预览图，供在 Atmosphere Desktop 中免费下载使用 |
| **品牌与媒体素材** | **保留权利 / 各自授权** | 官方场景成品、预览图、展示媒体、应用图标及品牌标识不在 MIT 许可范围内；转载、改编或商业使用前请核对各项素材的授权，第三方素材仍适用其各自许可 |

[MIT 许可证](LICENSE) · [第三方声明](docs/third-party.txt) · [灯塔海岸署名](docs/scenes/lighthouse-coast-licenses.txt) · [雪山草甸署名](docs/scenes/alpine-meadow-licenses.txt) · [品牌字体许可](docs/brand/Plus-Jakarta-Sans-LICENSE.txt)
