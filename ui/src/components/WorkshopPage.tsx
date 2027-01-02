import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Button,
  Checkbox,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Slider,
  Spinner,
  Switch,
  Tab,
  TabList,
  Tooltip,
} from '@fluentui/react-components';
import {
  ArrowExportUp16Regular,
  ArrowUpload20Regular,
  Copy16Regular,
  Delete16Regular,
  Edit16Regular,
  FullScreenMaximize16Regular,
  Image16Regular,
  ImageAdd20Regular,
  WeatherPartlyCloudyDay20Regular,
} from '@fluentui/react-icons';
import {
  DEFAULT_SCENE_EFFECTS,
  formatBytes,
  formatHour,
  GlassDropsMode,
  LibraryEntry,
  SceneEffects,
  SEASONS,
  seasonTitle,
  UiState,
  WEATHER_NAMES,
  weatherTitle,
} from '../types';
import { coverUrl, postAction } from '../bridge';
import { FloatingScroll } from './FloatingScroll';

interface WorkshopPageProps {
  state: UiState;
  previewSlotRef: React.RefObject<HTMLDivElement | null>;
  onOpenFullscreen: () => void;
  onDialogOpenChange: (open: boolean) => void;
}

interface ConfirmState {
  title: string;
  body: string;
  confirmLabel: string;
  onConfirm: () => void;
}

interface SlotThumbProps {
  src: string;
  alt: string;
  className?: string;
}

const SlotThumb: React.FC<SlotThumbProps> = ({ src, alt, className }) => {
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    setFailed(false);
  }, [src]);

  if (failed) {
    return (
      <div className={`workshop-thumb-placeholder ${className ?? ''}`} aria-label={alt}>
        <Image16Regular />
      </div>
    );
  }
  return (
    <img
      src={src}
      alt={alt}
      className={className ?? 'workshop-slot-thumb'}
      onError={() => setFailed(true)}
    />
  );
};

const SLOT_GROUPS: { title: string; items: [number, string, number?][] }[] = [
  {
    title: '四季',
    items: [
      [1, '春季晴图'],
      [2, '秋季晴图'],
      [3, '冬季晴图'],
    ],
  },
  {
    title: '天气与昼夜',
    items: [
      [18, '通用阴天'],
      [22, '春季阴天', 1],
      [24, '秋季阴天', 2],
      [19, '冬季阴天', 3],
      [6, '通用夜景'],
      [23, '春季夜景', 1],
      [25, '秋季夜景', 2],
      [20, '冬季夜景', 3],
      [5, '薄雾'],
    ],
  },
  {
    title: '积雪',
    items: [
      [10, '薄雪'],
      [14, '薄雪阴天', 10],
      [16, '薄雪夜景', 10],
      [11, '中雪'],
      [15, '中雪阴天', 11],
      [17, '中雪夜景', 11],
      [4, '厚雪'],
      [12, '厚雪阴天', 4],
      [13, '厚雪夜景', 4],
    ],
  },
  {
    title: '空间遮罩',
    items: [
      [8, '普通天空遮罩'],
      [21, '雪态天空遮罩', 8],
      [26, '室外遮蔽遮罩'],
      [27, '玻璃水珠遮罩'],
    ],
  },
];

// Extra tab (after the slot groups) showing the resolved layer fallback table
const FALLBACK_TAB = SLOT_GROUPS.length;

const DEPENDENTS: Record<number, number[]> = {
  1: [22, 23],
  2: [24, 25],
  3: [19, 20],
  10: [14, 16],
  11: [15, 17],
  4: [12, 13],
  8: [21],
};

// Native draft remains the source of committed slots; HTML controls send edits only.
export const WorkshopPage: React.FC<WorkshopPageProps> = ({
  state,
  previewSlotRef,
  onOpenFullscreen,
  onDialogOpenChange,
}) => {
  const w = state.workshop;
  const sc = state.scene;
  const [name, setName] = useState(w?.name ?? '');
  const [discrete, setDiscrete] = useState(w?.discrete ?? false);
  const [schedule, setSchedule] = useState<number[]>(w?.schedule ?? [301, 601, 901, 1201]);
  const [localHour, setLocalHour] = useState<number | null>(null);
  const [confirmState, setConfirmState] = useState<ConfirmState | null>(null);
  const [slotTab, setSlotTab] = useState(0);
  const hourTimerRef = useRef<number | null>(null);

  useEffect(() => {
    onDialogOpenChange(Boolean(confirmState));
  }, [confirmState, onDialogOpenChange]);

  useEffect(() => {
    if (!w) return;
    setName(w.name);
    setDiscrete(w.discrete);
    setSchedule(w.schedule);
  }, [w?.name, w?.discrete, w?.schedule.join(',')]);

  useEffect(() => {
    setLocalHour(null);
  }, [sc.hour]);

  useEffect(() => {
    return () => {
      if (hourTimerRef.current !== null) window.clearTimeout(hourTimerRef.current);
    };
  }, []);

  const editableItems = useMemo(
    () => state.library.filter((item) => item.editable),
    [state.library],
  );

  const openConfirm = (next: ConfirmState) => {
    (document.activeElement as HTMLElement | null)?.blur?.();
    setConfirmState(next);
  };

  const renderConfirmDialog = () => (
    <Dialog
      open={Boolean(confirmState)}
      onOpenChange={(_, data) => {
        if (!data.open) setConfirmState(null);
      }}
    >
      <DialogSurface>
        <DialogBody>
          <DialogTitle>{confirmState?.title}</DialogTitle>
          <DialogContent>{confirmState?.body}</DialogContent>
          <DialogActions>
            <Button appearance="secondary" onClick={() => setConfirmState(null)}>
              取消
            </Button>
            <Button
              appearance="primary"
              onClick={() => {
                const fn = confirmState?.onConfirm;
                setConfirmState(null);
                fn?.();
              }}
            >
              {confirmState?.confirmLabel ?? '继续'}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );

  // ==================== Empty / Hub State (No Active Draft) ====================
  if (!w) {
    return (
      <FloatingScroll resetKey="workshop-hub">
        <div className="page-shell workshop-hub">
          <div className="f-section-head is-first">
            <h2 className="f-section-title">新建与导入</h2>
          </div>

          <div className="workshop-hub-actions">
            <button
              type="button"
              className="f-card workshop-entry-card"
              onClick={() => {
                (document.activeElement as HTMLElement | null)?.blur?.();
                postAction('importCustomImage');
              }}
            >
              <span className="workshop-entry-icon is-accent">
                <ImageAdd20Regular />
              </span>
              <span className="workshop-entry-copy">
                <span className="workshop-entry-title">新建自定义壁纸</span>
                <span className="f-caption">
                  选择一张本地图片作为主图，可继续补充四季、阴夜、积雪与天空遮罩图层
                </span>
              </span>
            </button>

            <button
              type="button"
              className="f-card workshop-entry-card"
              onClick={() => {
                (document.activeElement as HTMLElement | null)?.blur?.();
                postAction('importWallpaper');
              }}
            >
              <span className="workshop-entry-icon">
                <ArrowUpload20Regular />
              </span>
              <span className="workshop-entry-copy">
                <span className="workshop-entry-title">导入 .atmos 壁纸包</span>
                <span className="f-caption">
                  从本地磁盘导入已打包好的 Atmosphere 场景包并加入壁纸库
                </span>
              </span>
            </button>
          </div>

          <div className="f-section-head">
            <h2 className="f-section-title">本机创建的自定义壁纸</h2>
            <span className="f-caption tabular">{editableItems.length} 个作品</span>
          </div>

          {editableItems.length === 0 ? (
            <div className="f-card workshop-empty-list">
              <Image16Regular style={{ opacity: 0.55 }} />
              <span className="f-caption">
                还没有本机创建的自定义壁纸，点击上方「新建自定义壁纸」开始制作。
              </span>
            </div>
          ) : (
            <div className="workshop-my-grid">
              {editableItems.map((item: LibraryEntry) => (
                <div key={item.id} className="f-card workshop-my-card">
                  <div className="workshop-my-thumb">
                    {coverUrl(item.id, state.coverRev) ? (
                      <img src={coverUrl(item.id, state.coverRev)} alt={item.name} />
                    ) : (
                      <div className="workshop-thumb-placeholder is-fill">
                        <Image16Regular />
                      </div>
                    )}
                  </div>
                  <div className="workshop-my-body">
                    <span className="workshop-my-name" title={item.name}>
                      {item.name}
                      {item.size > 0 && (
                        <span className="f-caption tabular workshop-my-size"> · {formatBytes(item.size)}</span>
                      )}
                    </span>
                    <span className="workshop-my-btns">
                      <Tooltip content="编辑作品" relationship="label">
                        <Button
                          size="small"
                          appearance="subtle"
                          icon={<Edit16Regular />}
                          aria-label="编辑作品"
                          onClick={() =>
                            openConfirm({
                              title: '编辑自定义壁纸',
                              body: `即将编辑「${item.name}」。保存并应用后会直接更新引用该作品的屏幕与收藏。是否继续？`,
                              confirmLabel: '开始编辑',
                              onConfirm: () => postAction('editWorkshop', { id: item.id }),
                            })
                          }
                        />
                      </Tooltip>
                      <Tooltip content="导出为 .atmos 文件" relationship="label">
                        <Button
                          size="small"
                          appearance="subtle"
                          icon={<ArrowExportUp16Regular />}
                          aria-label="导出作品"
                          onClick={() => postAction('exportWorkshop', { id: item.id })}
                        />
                      </Tooltip>
                    </span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
        {renderConfirmDialog()}
      </FloatingScroll>
    );
  }

  // ==================== Active Split-Pane Editor State ====================
  const activeScreen = state.screens[state.activeMonitorIndex] ?? state.screens[0];
  const isAutoHour = sc.hour === null;
  const sliderHour = localHour ?? sc.hour ?? 12;
  const dotClass = state.paused ? 'is-muted' : state.hasCandidate ? 'is-caution' : '';
  const statusText = state.loading
    ? state.applying
      ? '应用中…'
      : '加载中…'
    : state.hasCandidate
      ? '仅预览（未应用）'
      : '播放中';

  const commitHour = (v: number) => {
    setLocalHour(v);
    if (hourTimerRef.current !== null) window.clearTimeout(hourTimerRef.current);
    hourTimerRef.current = window.setTimeout(() => {
      postAction('setHour', { hour: v });
    }, 60);
  };

  const has = (slot: number) => w.slots.includes(slot);
  const hasSeasonSlots = [1, 2, 3].some(has);
  const thumb = (slot: number) =>
    `https://preview.atmosphere.invalid/cover/draft/${w.revision}/${slot}.webp?r=${state.coverRev}`;
  const busy = state.loading || state.applying;
  const validName =
    !!name.trim() &&
    new TextEncoder().encode(name.trim()).length <= 100 &&
    !/[\u0000-\u001f\u007f]/.test(name);
  const metaDirty =
    name.trim() !== w.name ||
    discrete !== w.discrete ||
    schedule.some((v, i) => v !== w.schedule[i]);

  const slotLabel = (slot: number | null) => {
    if (slot === null) return w.fallbackDescription;
    if (slot === 0) return '主图';
    return SLOT_GROUPS.flatMap((g) => g.items).find((item) => item[0] === slot)?.[1] ?? '当前图层';
  };
  const requestedLabel = (slot: number) => (slot === 0 ? '夏季 / 主图' : slotLabel(slot));

  const slotActions = ([slot, label, requires]: [number, string, number?]) => {
    const added = has(slot);
    const enabled =
      (requires === undefined || has(requires)) && (slot !== 21 || [4, 10, 11].some(has));
    const children = (DEPENDENTS[slot] || []).filter(has);
    if ([4, 10, 11].includes(slot) && [4, 10, 11].filter(has).length === 1 && has(21)) {
      children.push(21);
    }

    const handleRemove = () => {
      if (children.length > 0) {
        openConfirm({
          title: `移除「${label}」`,
          body: '移除该图层将同时移除依赖它的阴天/夜景图或天空遮罩，是否确定？',
          confirmLabel: '确认移除',
          onConfirm: () => postAction('removeWorkshopSlot', { slot, cascade: true }),
        });
        return;
      }
      postAction('removeWorkshopSlot', { slot, cascade: false });
    };

    const handlePick = () => {
      if (slot === 0) {
        postAction('workshopSlot', { slot });
        return;
      }
      const body =
        slot === 8 || slot === 21
          ? '天空遮罩须与主图保持完全一致的构图，非天空区域应为透明或纯黑（0）。是否继续选择图片？'
          : slot === 26
            ? '室外遮蔽遮罩须与主图同构图：白色（255）为窗外/檐外露天区，纯黑或透明（0）为室内、窗框或亭檐柱体遮蔽区。是否继续选择图片？'
            : slot === 27
              ? '玻璃水珠遮罩须与主图同构图：白色（255）为透明玻璃面（承接雨天水珠），纯黑或透明（0）为非玻璃区。是否继续选择图片？'
              : '附图将按等比填充并居中裁切至主图尺寸，添加后可在左侧实时预览检查对齐效果。是否继续选择图片？';
      openConfirm({
        title: `${added ? '更换' : '添加'}${label}`,
        body,
        confirmLabel: '选择图片',
        onConfirm: () => postAction('workshopSlot', { slot }),
      });
    };

    return { added, enabled, handlePick, handleRemove };
  };

  // Layer slot card (large thumbnail, same visual language as library cards)
  const renderSlotCard = (item: [number, string, number?]) => {
    const [slot, label] = item;
    const { added, enabled, handlePick, handleRemove } = slotActions(item);
    return (
      <div key={slot} className="workshop-slot-card">
        {added ? (
          <div className="workshop-slot-media">
            <SlotThumb src={thumb(slot)} alt={label} className="workshop-slot-img" />
            <span className="workshop-slot-card-btns">
              <Button size="small" appearance="subtle" disabled={busy} onClick={handlePick}>
                更换
              </Button>
              <Tooltip content="移除图层" relationship="label">
                <Button
                  size="small"
                  appearance="subtle"
                  icon={<Delete16Regular />}
                  disabled={busy}
                  aria-label={`移除${label}`}
                  onClick={handleRemove}
                />
              </Tooltip>
            </span>
          </div>
        ) : (
          <button
            type="button"
            className="workshop-slot-add"
            disabled={busy || !enabled}
            onClick={handlePick}
          >
            <ImageAdd20Regular />
            <span>{enabled ? '未添加 · 点击添加' : '需先添加前置图层'}</span>
          </button>
        )}
        <div className="workshop-slot-card-foot">
          <span className="workshop-slot-name" title={label}>
            {label}
          </span>
        </div>
      </div>
    );
  };

  const currentEffects: SceneEffects = w.effects ?? DEFAULT_SCENE_EFFECTS;
  const hasShelterOrGlass = has(26) || has(27);
  const submitEffects = (next: SceneEffects) => {
    const safeName = validName ? name.trim() : w.name;
    postAction('workshopMeta', { name: safeName, discrete, schedule, effects: next });
  };

  return (
    <div className="workshop-split-shell">
      {/* ==================== Left Column: Sticky D3D11 Preview + Compact Trial Controls ==================== */}
      <aside className="workshop-left-col">
        <div className="f-card stage-preview-card">
          <div className="monitor-bezel-shell">
            <div ref={previewSlotRef} className="preview-slot" id="preview-slot">
              {coverUrl(sc.package, state.coverRev) ? (
                <img
                  className="preview-fallback-img"
                  src={coverUrl(sc.package, state.coverRev)}
                  alt={state.packageName}
                />
              ) : null}
              {state.loading && (
                <div className="preview-loading-veil">
                  <Spinner size="tiny" appearance="inverted" />
                  <span>{state.applying ? '正在准备显示器…' : '正在加载场景…'}</span>
                </div>
              )}
            </div>
          </div>

          <div className="stage-preview-footer">
            <span className="stage-preview-footer-left">
              <span className={`dot ${dotClass}`} />
              <span>{statusText}</span>
              {activeScreen && (
                <>
                  <span>·</span>
                  <span className="tabular">
                    {activeScreen.w} × {activeScreen.h}
                  </span>
                </>
              )}
            </span>
            <span className="stage-preview-footer-actions">
              <Tooltip content="全屏预览" relationship="label" positioning="below">
                <Button
                  size="small"
                  appearance="subtle"
                  icon={<FullScreenMaximize16Regular />}
                  onClick={onOpenFullscreen}
                  aria-label="全屏预览"
                />
              </Tooltip>
            </span>
          </div>
        </div>

        {/* Compact Trial Preview Controls */}
        <div className="f-card workshop-trial-card">
          <div className="workshop-trial-head">
            <span className="ctrl-label" style={{ margin: 0 }}>
              实时试看环境
            </span>
            <span className="f-caption tabular">
              {seasonTitle(sc.season, sc.frozen_water, state.supportsFrozen)} ·{' '}
              {weatherTitle(sc, state.forecast, state.weatherTag)}
            </span>
          </div>

          {/* Time Slider */}
          <div>
            <div className="ctrl-row-head">
              <span className="f-caption" style={{ fontWeight: 600, color: 'var(--atm-text-primary)' }}>
                光影时刻
              </span>
              <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <span className="tabular" style={{ fontSize: 12.5, fontWeight: 600, color: 'var(--atm-accent-text)' }}>
                  {isAutoHour ? '自动' : formatHour(sliderHour)}
                </span>
                <Checkbox
                  size="medium"
                  label="跟随实时"
                  checked={isAutoHour}
                  onChange={(_, data) => {
                    setLocalHour(null);
                    postAction('setHour', { hour: data.checked ? null : sliderHour });
                  }}
                />
              </div>
            </div>
            <Slider
              className="time-slider"
              size="small"
              min={0}
              max={23.75}
              step={0.25}
              value={sliderHour}
              style={{ width: '100%' }}
              aria-label="光影时刻"
              onChange={(_, data) => commitHour(data.value)}
            />
          </div>

          {/* Season Quick Row */}
          <div>
            <div className="ctrl-row-head">
              <span className="f-caption" style={{ fontWeight: 600, color: 'var(--atm-text-primary)' }}>
                季节
              </span>
            </div>
            <div className="season-row">
              {SEASONS.map((s) => (
                <button
                  key={s.id}
                  className={`f-choice-btn${sc.season === s.id ? ' is-active' : ''}`}
                  onClick={() => postAction('setSeason', { season: s.id, frozenWater: false })}
                >
                  {s.name}
                </button>
              ))}
            </div>
          </div>

          {/* Weather Selector */}
          <div className="workshop-trial-weather-row">
            <label className="f-caption" htmlFor="workshop-trial-weather" style={{ fontWeight: 600, color: 'var(--atm-text-primary)' }}>
              天气试看
            </label>
            <select
              id="workshop-trial-weather"
              className="workshop-select"
              style={{ flex: 1 }}
              value={sc.kind}
              onChange={(e) => postAction('setWeather', { kind: Number(e.target.value) })}
            >
              {WEATHER_NAMES.map((label, idx) => (
                <option key={label} value={idx}>
                  {label}
                </option>
              ))}
            </select>
          </div>

          {/* Custom Wallpaper Effects */}
          <div className="workshop-left-effects">
            <div className="workshop-effects-title">
              <WeatherPartlyCloudyDay20Regular
                style={{ width: 15, height: 15, color: 'var(--atm-accent-text)' }}
              />
              <span className="f-caption" style={{ fontWeight: 600, color: 'var(--atm-text-primary)' }}>
                自定义壁纸效果
              </span>
            </div>
            <div className="workshop-left-switches">
              <Tooltip
                content="开启后随昼夜和阴雨柔和调整画面明暗色调；关闭后不额外改变底图色调"
                relationship="label"
              >
                <Switch
                  label="原图光影调色"
                  labelPosition="before"
                  disabled={busy}
                  checked={sc.custom_tint}
                  onChange={(_, d) => postAction('setCustomEffects', { customTint: d.checked })}
                />
              </Tooltip>
              {!has(8) && (
                <Tooltip
                  content="默认关闭以避免云层或天体遮挡前景；大面积天空的风景图可按需开启"
                  relationship="label"
                >
                  <Switch
                    label="天空与云层特效"
                    labelPosition="before"
                    disabled={busy}
                    checked={sc.custom_sky}
                    onChange={(_, d) => postAction('setCustomEffects', { customSky: d.checked })}
                  />
                </Tooltip>
              )}
            </div>
          </div>
        </div>
      </aside>

      {/* ==================== Right Column: Full-Height Scrollable Workshop Editor ==================== */}
      <section className="f-card workshop-right-col">
        <div className="workshop-right-header">
          <div className="workshop-header-titles">
            <h2 className="workshop-header-title">
              {w.replacing ? '编辑自定义壁纸' : '新建自定义壁纸'}
            </h2>
            <span className="f-caption tabular">
              {w.slots.length} 张素材
              {w.size > 0 ? ` · ${formatBytes(w.size)}` : ''}
              {w.replacing ? ' · 应用后直接更新原作品并保留 ID' : ''}
            </span>
          </div>
          <Tooltip content="将当前草稿保存为一份新的自定义壁纸作品" relationship="label">
            <Button
              size="small"
              icon={<Copy16Regular />}
              disabled={busy}
              onClick={() => postAction('saveWorkshopAs')}
            >
              另存为新作品
            </Button>
          </Tooltip>
        </div>

        <FloatingScroll resetKey={`workshop-editor-${w.revision}`}>
          <div className="workshop-right-body">
            {/* 1. 基础信息与主图（紧凑两行） */}
            <section className="workshop-section is-compact">
              <div className="workshop-form-row">
                <label className="workshop-field-label" htmlFor="workshop-name">
                  名称
                </label>
                <input
                  id="workshop-name"
                  className="workshop-text-input is-name"
                  value={name}
                  placeholder="输入壁纸名称"
                  onChange={(e) => setName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && validName && !busy && metaDirty) {
                      postAction('workshopMeta', {
                        name: name.trim(),
                        discrete,
                        schedule,
                        effects: currentEffects,
                      });
                    }
                  }}
                />
                <Button
                  size="small"
                  disabled={!validName || busy || !metaDirty}
                  onClick={() =>
                    postAction('workshopMeta', {
                      name: name.trim(),
                      discrete,
                      schedule,
                      effects: currentEffects,
                    })
                  }
                >
                  更新
                </Button>
                {!validName && (
                  <span className="workshop-error-text is-inline" role="alert">
                    名称不可为空、含控制字符或超过 100 UTF-8 字节
                  </span>
                )}
              </div>

              <div className="workshop-form-row">
                <span className="workshop-field-label">主图</span>
                <Button
                  size="small"
                  disabled={busy}
                  onClick={() => postAction('workshopSlot', { slot: 0 })}
                >
                  更换
                </Button>
                <span className="workshop-form-divider" aria-hidden="true" />
                <Tooltip
                  content="默认保留当前桌面的时间、天气和季节；勾选后应用时同步使用上方试看环境"
                  relationship="label"
                >
                  <Checkbox
                    checked={w.applyTrial}
                    disabled={busy}
                    label="应用时同时使用当前试看环境"
                    onChange={(_, d) => postAction('setWorkshopTrial', { apply: d.checked === true })}
                  />
                </Tooltip>
              </div>
            </section>

            {/* 2. 季节切换策略（单行常驻） */}
            <section className="workshop-section is-compact">
              <div className="workshop-form-row">
                <Tooltip
                  content={
                    hasSeasonSlots
                      ? '不同季节照片构图不一致时建议选择「离散切换」'
                      : '添加任意季节晴图后可切换渐进融合或离散切换'
                  }
                  relationship="label"
                >
                  <span className="workshop-field-label">季节切换</span>
                </Tooltip>
                <select
                  className="workshop-select"
                  disabled={busy || !hasSeasonSlots}
                  value={discrete ? 'discrete' : 'blend'}
                  onChange={(e) => setDiscrete(e.target.value === 'discrete')}
                >
                  <option value="blend">渐进融合</option>
                  <option value="discrete">离散切换</option>
                </select>
                {discrete &&
                  ['春', '夏', '秋', '冬'].map((label, i) => (
                    <label key={label} className="workshop-inline-field">
                      <span>{label}</span>
                      <input
                        className="workshop-text-input is-short tabular"
                        type="number"
                        min={101}
                        max={1231}
                        disabled={busy || !hasSeasonSlots}
                        value={schedule[i]}
                        onChange={(e) =>
                          setSchedule((old) =>
                            old.map((v, j) => (i === j ? Number(e.target.value) : v)),
                          )
                        }
                      />
                    </label>
                  ))}
                <Button
                  size="small"
                  disabled={busy || !validName || !hasSeasonSlots}
                  onClick={() =>
                    postAction('workshopMeta', {
                      name: name.trim(),
                      discrete,
                      schedule,
                      effects: currentEffects,
                    })
                  }
                >
                  更新
                </Button>
              </div>
            </section>

            {/* 2.5 场景特效声明 */}
            <section className="workshop-section is-compact">
              <div className="workshop-form-row">
                <Tooltip
                  content="控制雨天及雨后屏幕/窗面水珠的默认显示方式；需添加室外遮蔽遮罩或玻璃水珠遮罩后才能选择「仅限遮罩区」"
                  relationship="label"
                >
                  <span className="workshop-field-label">雨天水珠</span>
                </Tooltip>
                <select
                  className="workshop-select"
                  disabled={busy}
                  value={currentEffects.glassDrops}
                  onChange={(e) =>
                    submitEffects({
                      ...currentEffects,
                      glassDrops: e.target.value as GlassDropsMode,
                    })
                  }
                >
                  <option value="fullscreen">全屏镜头水珠</option>
                  <option value="mask" disabled={!hasShelterOrGlass}>
                    仅限遮罩区{hasShelterOrGlass ? '' : '（需室外/玻璃遮罩）'}
                  </option>
                  <option value="off">关闭水珠</option>
                </select>
              </div>
              <div className="workshop-form-row" style={{ flexWrap: 'wrap', gap: '4px 12px' }}>
                <span className="workshop-field-label">场景特效</span>
                {(
                  [
                    ['petals', '春花'],
                    ['leaves', '秋叶'],
                    ['fireflies', '流萤'],
                    ['dust', '微尘'],
                    ['fog', '浓雾'],
                    ['cloudShadows', '云影'],
                    ['lightning', '雷电'],
                  ] as const
                ).map(([key, label]) => (
                  <Checkbox
                    key={key}
                    size="medium"
                    disabled={busy}
                    label={label}
                    checked={currentEffects[key]}
                    onChange={(_, d) =>
                      submitEffects({ ...currentEffects, [key]: d.checked === true })
                    }
                  />
                ))}
              </div>
            </section>

            {/* 3. 多图层素材管理 */}
            <section className="workshop-section is-compact is-slots">
              <div className="workshop-strategy-head" style={{ marginBottom: 0 }}>
                <span className="ctrl-label" style={{ margin: 0 }}>
                  多图层素材
                </span>
                <span className="f-caption">新增图像会实时渲染到左侧预览</span>
              </div>

              <TabList
                className="workshop-slot-tabs"
                size="small"
                selectedValue={slotTab}
                onTabSelect={(_, data) => setSlotTab(Number(data.value))}
              >
                {SLOT_GROUPS.map((g, idx) => (
                  <Tab key={g.title} value={idx}>
                    {g.title}{' '}
                    <span className="f-caption tabular">
                      {g.items.filter(([slot]) => has(slot)).length}/{g.items.length}
                    </span>
                  </Tab>
                ))}
                <Tab value={FALLBACK_TAB}>图层来源与回退</Tab>
              </TabList>

              <div className="workshop-slot-panel">
                {slotTab === FALLBACK_TAB ? (
                  <div className="workshop-table-wrap">
                    <table className="workshop-fallback-table">
                      <thead>
                        <tr>
                          <th>季节 / 雪档</th>
                          <th>晴图</th>
                          <th>阴天</th>
                          <th>薄雾</th>
                          <th>夜晚</th>
                        </tr>
                      </thead>
                      <tbody>
                        {w.fallbacks.map((row) => (
                          <tr key={row.requested}>
                            <th>{requestedLabel(row.requested)}</th>
                            <td>{slotLabel(row.base)}</td>
                            <td>{slotLabel(row.overcast)}</td>
                            <td>{slotLabel(row.mist)}</td>
                            <td>{slotLabel(row.night)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                    <p className="workshop-hint" style={{ marginTop: 6 }}>
                      {w.fallbacks.some((r) => r.requested === 4)
                        ? '地面积雪最多到厚雪。'
                        : w.fallbacks.some((r) => r.requested === 11)
                          ? '地面积雪最多到中雪。'
                          : w.fallbacks.some((r) => r.requested === 10)
                            ? '地面积雪最多到薄雪。'
                            : '没有地面雪图：空中正常飘雪，地面保持原图。'}
                    </p>
                  </div>
                ) : (
                  <>
                    <div className="workshop-slot-grid">
                      {(SLOT_GROUPS[slotTab] ?? SLOT_GROUPS[0]).items.map((item, i, all) => (
                        <React.Fragment key={item[0]}>
                          {renderSlotCard(item)}
                          {/* 积雪按薄 / 中 / 厚每排 3 张，第 4 格留空以保持与其他 Tab 等宽 */}
                          {slotTab === 2 && i % 3 === 2 && i < all.length - 1 && <div aria-hidden="true" />}
                        </React.Fragment>
                      ))}
                    </div>

                    {slotTab === 2 && (
                      <p className="workshop-hint" style={{ marginTop: 8 }}>
                        {[4, 10, 11].some(has)
                          ? '地面积雪仅使用已添加的晴雪档。'
                          : '未添加积雪图：空中正常飘雪，地面保持原图。'}
                      </p>
                    )}

                    {slotTab === 3 && [8, 21, 26, 27].some(has) && (
                      <div className="workshop-mask-section" style={{ marginTop: 10 }}>
                        <p className="workshop-hint" style={{ marginTop: 0, marginBottom: 8 }}>
                          蓝色高亮区域为各遮罩允许生效的范围（天空 / 室外露天 / 玻璃水珠区域缩略检查）。
                        </p>
                        <div className="workshop-mask-grid">
                          {[8, 21, 26, 27]
                            .filter(has)
                            .map((slot) => (
                              <div key={slot} className="workshop-mask-card">
                                <div className="workshop-mask-preview">
                                  <SlotThumb
                                    src={thumb(slot === 21 ? ([4, 11, 10].find(has) ?? 0) : 0)}
                                    alt="背景图"
                                    className="workshop-mask-bg"
                                  />
                                  <div
                                    aria-label="遮罩叠色预览"
                                    className="workshop-mask-overlay"
                                    style={{
                                      maskImage: `url(${thumb(slot)})`,
                                      WebkitMaskImage: `url(${thumb(slot)})`,
                                    }}
                                  />
                                </div>
                                <span className="f-caption">
                                  {slot === 8
                                    ? '普通天空'
                                    : slot === 21
                                      ? '雪态天空'
                                      : slot === 26
                                        ? '室外遮蔽'
                                        : '玻璃水珠'}
                                </span>
                              </div>
                            ))}
                        </div>
                      </div>
                    )}
                  </>
                )}
              </div>
            </section>
          </div>
        </FloatingScroll>
      </section>

      {renderConfirmDialog()}
    </div>
  );
};
