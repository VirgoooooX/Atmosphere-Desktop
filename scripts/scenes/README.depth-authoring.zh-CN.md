# 通用真实深度导出（离线）

`export_depth_scene.py` 接收已打开的真实 Blender 场景。输出 ATDP1、R16深度、R8语义、四张32位 EXR (Depth、Normal、Position、Object Index) 与 report.json。不修改 .blend，也不修改 .atmos。

## 运行
在 Blender 5.2.6 中：

```powershell
& <Blender.exe> -b --disable-autoexec --python-exit-code 2 --threads 2 <scene.blend> --python <export_depth_scene.py> -- --out <new-output-dir> --base-pack <exact-visual.atmos> --threads 2
```

任何相机变化、材质/遮挡/季节几何变化，应重新导出真实深度；同一固定相机场景的多个雪厚状态必须逐个导出。要验证其他状态相机一致，用 `--reference <clear.atdp>`（或已有 camera JSON）。可选 `--semantic-map <authored-rules.json>` 显式指定对象名或前缀语义；灯塔样例 `lighthouse-semantic-map.json` 将真实屋顶雪毯归类为建筑。通用雪帽未获准确类别时保留未知，不冒认接触面。

常规 Blender Object Pass Index：0未知，1植被，2地面，3建筑，4水面，5礁石，6玻璃/不确定位。0和6不应被碰撞系统视为确定的可落地材质。无需为特定场景修改运行时代码。

## 资源限制与标定

- 默认960×540，支持16:9至3840×2160；固定透视相机、方形像素、禁用景深与画幅裁切。
- 原场景几何、材质和透明度保留；CPU Cycles 首次可见面数据通道，一样本；CPU 合成器，双线程默认。无需 GPU/HIP。
- 内参由 Blender camera.view_frame(scene) 按透视平面实际边界计算（支持相机偏移），验证世界 Position 的重投影及轴向 Z。灯塔21mm、36mm传感器、水平适配时 960×540 对应 fx=fy=560、cx=480、cy=270。
- 深度为正相机轴向距离，0.05–100000m 对数映射至0..65534，65535无效。ATDP1用原包图层+遮罩有序字节CRC绑定，外层完整包CRC校验；相机参数与深度/语义 payload CRC另行校验。
- 脚本运行前检查可用内存；本机实际专用守卫 guard.py 采用9.5GiB启动、5.5GiB停止自己的进程阈值及 BELOW_NORMAL CPU优先级。通用脚本本身不替代外部资源守卫。
- 必须留档原场景/贴图/许可、场景包、脚本、语义映射、相机数据、各状态 ATDP 与报告、原始 EXR。实际包生成流程独立，以免扰动已发布资料。

## 本轮真实验证证据

本目录内 summer-clear、sunny-thin、sunny-medium、sunny-thick 的 ATDP/EXR/report.json 已由此前单场景脚本实际导出，源 .blend SHA、相机、图像CRC、输出CRC和SHA已保存。晴天新旧编码在共同有效区域 P99 差0，IoU0.99918；所有雪状态重投影 P95小于0.001px。通用脚本在同一实测逻辑上抽取配置，已通过 Python AST 校验、真实包CRC校验及灯塔内参计算式核对，本次未重新调用 Blender，通用路径需要未来实际运行验收。
