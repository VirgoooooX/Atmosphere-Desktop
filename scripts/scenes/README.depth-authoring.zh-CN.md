# 通用真实深度导出（离线）

`export_depth_scene.py` 接收已打开的真实 Blender 场景。输出 ATDP1、R16深度、R8语义、四张32位 EXR (Depth、Normal、Position、Object Index) 与 report.json。不修改 .blend，也不修改 .atmos。

## 何时运行

新建真实几何场景、变更机位或重做遮挡时，按[深度规范](../../docs/depth-particles.md)逐态制作。下面以自建场景为例，需准备 Blender、工程文件和对应的图像包。先确认内存余量，再从仓库根目录运行，输出目录必须不存在。

```powershell
blender -b --disable-autoexec --python-exit-code 2 --threads 2 scene-sources/example.blend --python scripts/scenes/export_depth_scene.py -- --out .run/example-depth --base-pack scene-sources/example.atmos --threads 2
```

检查输出目录中的 `summer-clear.atdp`、`depth.r16`、`semantic.r8`、四张 EXR 和 `report.json`。新场景应换用本场景的工程、图像包和语义规则。`--base-pack` 绑定实际编码后的有序图像字节。不能直接借用另一场景的包。

任何相机变化、材质/遮挡/季节几何变化，应重新导出真实深度；同一固定相机场景的多个雪厚状态必须逐个导出。要验证其他状态相机一致，用 `--reference <clear.atdp>`（或已有 camera JSON）。可选 `--semantic-map <authored-rules.json>` 显式指定对象名或前缀语义。通用雪帽未获准确类别时保留未知，不冒认接触面。

常规 Blender Object Pass Index：0未知，1植被，2地面，3建筑，4水面，5礁石，6玻璃/不确定位。0和6不应被碰撞系统视为确定的可落地材质。无需为特定场景修改运行时代码。

## 资源限制与标定

- 默认960×540，支持16:9至3840×2160；固定透视相机、方形像素、禁用景深与画幅裁切。
- 原场景几何、材质和透明度保留；CPU Cycles 首次可见面数据通道，一样本；CPU 合成器，双线程默认。无需 GPU/HIP。
- 内参由 Blender camera.view_frame(scene) 按透视平面实际边界计算（支持相机偏移），验证世界 Position 的重投影及轴向 Z。灯塔21mm、36mm传感器、水平适配时 960×540 对应 fx=fy=560、cx=480、cy=270。
- 深度为正相机轴向距离，0.05–100000m 对数映射至0..65534，65535无效。ATDP1用原包图层+遮罩有序字节CRC绑定，外层完整包CRC校验；相机参数与深度/语义 payload CRC另行校验。
- 运行前另行检查可用内存。
- 必须留档原场景/贴图/许可、场景包、脚本、语义映射、相机数据、各状态 ATDP 与报告、原始 EXR。实际包生成流程独立，以免扰动已发布资料。
