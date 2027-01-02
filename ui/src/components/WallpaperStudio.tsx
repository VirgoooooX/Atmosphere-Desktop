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
  Menu,
  MenuButton,
  MenuDivider,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  Slider,
  Spinner,
  Switch,
  Tab,
  TabList,
  Tooltip,
} from '@fluentui/react-components';
import {
  Add16Regular,
  ArrowDownload16Regular,
  ArrowShuffle16Regular,
  ArrowSync16Regular,
  ArrowUpload16Regular,
  Checkmark12Regular,
  ChevronLeft16Regular,
  ChevronRight16Regular,
  Cloud20Regular,
  Delete16Regular,
  FullScreenMaximize16Regular,
  Heart16Filled,
  Heart16Regular,
  Image16Regular,
  Info16Regular,
  MoreHorizontal16Regular,
  Pause16Regular,
  Play16Regular,
  Sparkle20Regular,
  WeatherBlowingSnow20Regular,
  WeatherCloudy20Regular,
  WeatherDrizzle20Regular,
  WeatherFog20Regular,
  WeatherPartlyCloudyDay20Regular,
  WeatherRain20Regular,
  WeatherRainShowersDay20Regular,
  WeatherRainSnow20Regular,
  WeatherSnow20Regular,
  WeatherSnowflake20Regular,
  WeatherSunny20Regular,
  WeatherThunderstorm20Regular,
} from '@fluentui/react-icons';
import {
  formatBytes,
  formatHour,
  LibraryEntry,
  MODES,
  MOON_PHASES,
  PRESET_GROUPS,
  sameSceneId,
  sceneEqual,
  SEASONS,
  seasonTitle,
  UiState,
  WEATHER_NAMES,
  weatherTitle,
  WorkspaceTab,
} from '../types';
import { coverUrl, postAction } from '../bridge';
import { FloatingScroll } from './FloatingScroll';

interface WallpaperStudioProps {
  onWeather: () => void;
  state: UiState;
  workspaceTab: WorkspaceTab;
  onWorkspaceTab: (tab: WorkspaceTab) => void;
  previewSlotRef: React.RefObject<HTMLDivElement | null>;
  onOpenFullscreen: () => void;
  onDialogOpenChange: (open: boolean) => void;
}

function WeatherGlyph({ index }: { index: number }) {
  switch (index) {
    case 0: return <Sparkle20Regular />;
    case 1: return <WeatherSunny20Regular />;
    case 2: return <WeatherPartlyCloudyDay20Regular />;
    case 3: return <WeatherCloudy20Regular />;
    case 4: return <Cloud20Regular />;
    case 5: return <WeatherFog20Regular />;
    case 6: return <WeatherDrizzle20Regular />;
    case 7: return <WeatherRain20Regular />;
    case 8: return <WeatherRainShowersDay20Regular />;
    case 9: return <WeatherThunderstorm20Regular />;
    case 10: return <WeatherSnow20Regular />;
    case 11: return <WeatherSnow20Regular />;
    case 12: return <WeatherSnowflake20Regular />;
    case 13: return <WeatherBlowingSnow20Regular />;
    default: return <WeatherRainSnow20Regular />;
  }
}

function MoonDisc({ phase }: { phase: number | null }) {
  if (phase === null) {
    return <Sparkle20Regular style={{ width: 20, height: 20 }} />;
  }
  const r = 8.4;
  const cx = 12;
  const cy = 12;
  if (phase === 0) {
    return (
      <svg width="20" height="20" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="8.4" fill="#E3E3E3" stroke="#999" strokeWidth="1.1" />
      </svg>
    );
  }
  if (Math.abs(phase - 0.5) < 0.01) {
    return (
      <svg width="20" height="20" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="8.4" fill="var(--atm-accent)" />
      </svg>
    );
  }
  const waxing = phase < 0.5;
  const k = Math.cos(phase * Math.PI * 2);
  const rx = Math.abs(k) * r;
  const s1 = waxing ? 1 : 0;
  const s2 = waxing ? (k > 0 ? 0 : 1) : (k > 0 ? 1 : 0);
  return (
    <svg width="20" height="20" viewBox="0 0 24 24">
      <circle cx="12" cy="12" r="8.4" fill="#E3E3E3" stroke="#A6A6A6" strokeWidth="1.1" />
      <path
        d={`M ${cx} ${cy - r} A ${r} ${r} 0 0 ${s1} ${cx} ${cy + r} A ${rx.toFixed(2)} ${r} 0 0 ${s2} ${cx} ${cy - r} Z`}
        fill="var(--atm-accent)"
      />
    </svg>
  );
}

interface ShelfNavState {
  canLeft: boolean;
  canRight: boolean;
  scrollByDir: (dir: -1 | 1) => void;
}

function useHorizontalShelf(
  itemCount: number,
  activeKey: string,
): [React.RefObject<HTMLDivElement | null>, ShelfNavState] {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const [canLeft, setCanLeft] = useState(false);
  const [canRight, setCanRight] = useState(false);

  const syncArrows = () => {
    const el = trackRef.current;
    if (!el) {
      setCanLeft(false);
      setCanRight(false);
      return;
    }
    const maxScroll = el.scrollWidth - el.clientWidth;
    setCanLeft(el.scrollLeft > 2);
    setCanRight(maxScroll - el.scrollLeft > 2);
  };

  useEffect(() => {
    syncArrows();
    const raf = requestAnimationFrame(syncArrows);
    const el = trackRef.current;
    if (!el) return () => cancelAnimationFrame(raf);
    const ro = new ResizeObserver(syncArrows);
    ro.observe(el);
    const onScroll = () => syncArrows();
    const onWheel = (e: WheelEvent) => {
      const maxScroll = el.scrollWidth - el.clientWidth;
      if (maxScroll <= 2) return;
      if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
        const goingRight = e.deltaY > 0;
        const canMove = goingRight ? maxScroll - el.scrollLeft > 1 : el.scrollLeft > 1;
        if (canMove) {
          e.preventDefault();
          el.scrollLeft += e.deltaY;
          syncArrows();
        }
      }
    };
    el.addEventListener('scroll', onScroll, { passive: true });
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      el.removeEventListener('scroll', onScroll);
      el.removeEventListener('wheel', onWheel);
    };
  }, [itemCount, activeKey]);

  const scrollByDir = (dir: -1 | 1) => {
    const el = trackRef.current;
    if (!el) return;
    const step = Math.max(240, Math.round(el.clientWidth * 0.78));
    el.scrollBy({ left: dir * step, behavior: 'smooth' });
  };

  return [trackRef, { canLeft, canRight, scrollByDir }];
}

const ShelfNavButtons: React.FC<{ nav: ShelfNavState; label: string }> = ({ nav, label }) => {
  if (!nav.canLeft && !nav.canRight) return null;
  return (
    <div className="shelf-nav-group" role="group" aria-label={label}>
      <button
        type="button"
        className="shelf-nav-btn"
        disabled={!nav.canLeft}
        aria-label="向左翻页"
        onClick={() => nav.scrollByDir(-1)}
      >
        <ChevronLeft16Regular />
      </button>
      <button
        type="button"
        className="shelf-nav-btn"
        disabled={!nav.canRight}
        aria-label="向右翻页"
        onClick={() => nav.scrollByDir(1)}
      >
        <ChevronRight16Regular />
      </button>
    </div>
  );
};

export const WallpaperStudio: React.FC<WallpaperStudioProps> = ({
  state,
  workspaceTab,
  onWorkspaceTab,
  previewSlotRef,
  onOpenFullscreen,
  onDialogOpenChange,
  onWeather,
}) => {
  const [filter, setFilter] = useState<'all' | 'installed' | 'official'>('all');
  const [dateDraft, setDateDraft] = useState<string>(state.scene.date ?? '');
  const [detailScene, setDetailScene] = useState<LibraryEntry | null>(null);
  const [removeScene, setRemoveScene] = useState<LibraryEntry | null>(null);
  const [editScene, setEditScene] = useState<LibraryEntry | null>(null);
  const [localHour, setLocalHour] = useState<number | null>(null);
  const hourTimerRef = useRef<number | null>(null);

  useEffect(() => {
    setDateDraft(state.scene.date ?? '');
  }, [state.scene.date]);

  useEffect(() => {
    onDialogOpenChange(Boolean(detailScene || removeScene || editScene));
  }, [detailScene, removeScene, editScene, onDialogOpenChange]);

  const sc = state.scene;
  const activeScreen = state.screens[state.activeMonitorIndex] ?? state.screens[0];
  const fallback = activeScreen?.fallback && !state.hasCandidate;
  const faved = useMemo(
    () => state.favorites.some((f) => sceneEqual(f, sc)),
    [state.favorites, sc],
  );
  const activeEntry = useMemo(
    () => state.library.find((x) => sameSceneId(x.id, sc.package)),
    [state.library, sc.package],
  );

  const sliderHour = localHour ?? sc.hour ?? 12;
  const isAutoHour = sc.hour === null && localHour === null;

  const commitHour = (value: number) => {
    setLocalHour(value);
    if (hourTimerRef.current !== null) window.clearTimeout(hourTimerRef.current);
    hourTimerRef.current = window.setTimeout(() => {
      postAction('setHour', { hour: value });
      setLocalHour(null);
    }, 35);
  };

  const filteredLibrary = useMemo(() => {
    return state.library.filter((item) => {
      if (filter === 'installed') return item.installed;
      if (filter === 'official') return item.official;
      return true;
    });
  }, [state.library, filter]);

  const [libraryTrackRef, libraryNav] = useHorizontalShelf(filteredLibrary.length, workspaceTab);
  const [favTrackRef, favNav] = useHorizontalShelf(state.favorites.length + 1, workspaceTab);

  const statusText = state.loading
    ? state.applying
      ? '正在应用…'
      : '正在加载高清场景…'
    : state.hasCandidate
      ? '仅预览（未应用）'
      : state.paused
        ? '已暂停'
        : activeScreen?.reason ?? '播放中';

  const dotClass = state.hasCandidate
    ? 'is-caution'
    : state.paused || activeScreen?.reason !== '播放中'
      ? 'is-muted'
      : '';

  const cycleOpts =
    sc.mode === 3
      ? [
          [0, '手动'],
          [30, '30 秒'],
          [60, '1 分钟'],
          [300, '5 分钟'],
          [900, '15 分钟'],
        ]
      : [
          [0, '停止'],
          [60, '1 分钟'],
          [300, '5 分钟'],
          [900, '15 分钟'],
          [3600, '60 分钟'],
        ];

  const handleCardClick = (item: LibraryEntry) => {
    if (!item.installed) {
      if (item.downloadDone !== null) {
        postAction('cancelDownload');
      } else {
        postAction('downloadWallpaper', { id: item.id });
      }
      return;
    }
    postAction('selectWallpaper', { id: item.id });
  };

  const atmosphereContent = (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
      <div>
        <div className="ctrl-label" style={{ marginBottom: 8 }}>
          天气条件
        </div>
        <div className="weather-compact-grid">
          {WEATHER_NAMES.map((name, idx) => (
            <button
              key={name}
              className={`w-cell${sc.kind === idx ? ' is-active' : ''}`}
              onClick={() => postAction('setWeather', { kind: idx })}
            >
              <WeatherGlyph index={idx} />
              <span>{name}</span>
            </button>
          ))}
        </div>
      </div>

      <div>
        <div className="ctrl-label" style={{ marginBottom: 8 }}>
          四季精选（20 组）
        </div>
        <div className="preset-table">
          {PRESET_GROUPS.map((group) => (
            <div key={group.label} className="preset-line">
              <span className="preset-season-lbl">{group.label}</span>
              {group.items.map((it) => {
                const active = sc.pick === it.index + 1 && !sc.modified;
                return (
                  <button
                    key={it.index}
                    className={`f-choice-btn${active ? ' is-active' : ''}`}
                    onClick={() => postAction('applyPreset', { index: it.index })}
                  >
                    {it.name}
                  </button>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </div>
  );

  return (
    <div className="studio-shell">
      {/* ==================== Pinned Upper Single Live Preview Stage ==================== */}
      <div className="studio-stage-grid">
        <div className="f-card stage-preview-card">
          <div className="monitor-bezel-shell">
            <div ref={previewSlotRef} className="preview-slot" id="preview-slot">
              {coverUrl(fallback ? '@system' : sc.package, state.coverRev, activeScreen?.systemVersion) ? (
                <img
                  className="preview-fallback-img"
                  src={coverUrl(fallback ? '@system' : sc.package, state.coverRev, activeScreen?.systemVersion)}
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
              <span title={statusText}>{state.independent ? '显示器 ' + (state.activeMonitorIndex + 1) : '主屏'} · {statusText}</span>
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
              <span className="tabular" style={{ marginRight: 4 }}>
                {seasonTitle(sc.season, sc.frozen_water, state.supportsFrozen)} ·{' '}
                {weatherTitle(sc, state.forecast, state.weatherTag)} ·{' '}
                {isAutoHour ? '实时' : formatHour(sliderHour)}
              </span>
              {!state.hasCandidate && (
                <Tooltip content={faved ? '移出收藏' : '收藏当前氛围'} relationship="label" positioning="below">
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={faved ? <Heart16Filled style={{ color: '#C42B1C' }} /> : <Heart16Regular />}
                    onClick={() => postAction('toggleFavorite')}
                    aria-label={faved ? '移出收藏' : '收藏当前氛围'}
                  />
                </Tooltip>
              )}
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

        {/* High-Frequency Atmosphere Controls */}
        <FloatingScroll className="f-card stage-controls-scroll">
        <div className="stage-control-card">
          <div className="stage-scene-bar">
            <div className="stage-scene-title-group">
              <h1 className="stage-scene-name">{fallback ? activeEntry?.name || sc.package : state.packageName || '跟随系统壁纸'}</h1>
              <span className="f-caption tabular">
                {sc.package === '@system' ? '系统' : activeEntry?.official ? '官方' : '本地'} · {state.hasCandidate ? '预览中' : fallback ? '临时显示系统壁纸' : '使用中'}
                {activeEntry && activeEntry.version > 0 ? ` · v${activeEntry.version}` : ''}
              </span>
            </div>
            <div style={{ display: 'inline-flex', gap: 6, flexShrink: 0 }}>
              <Button
                size="small"
                icon={<ArrowShuffle16Regular />}
                onClick={() => postAction('randomPreset')}
              >
                随机
              </Button>
              <Button
                size="small"
                icon={state.paused ? <Play16Regular /> : <Pause16Regular />}
                onClick={() => postAction('togglePause')}
              >
                {state.paused ? '继续' : '暂停'}
              </Button>
            </div>
          </div>

          <div className="source-line">
            {fallback || (sc.package === '@system' && activeScreen?.systemError) ?
              <Button size="small" appearance="transparent" title={state.recoveryError} onClick={() => postAction('retrySource')}>
                {fallback ? state.mountainPending && sc.package === 'mountain' ? '山谷林海待恢复' : '场景加载失败' : '暂时无法读取系统壁纸'} · 重试
              </Button> : <>
                <span>{state.weatherManual ? '手动指定 · ' : ''}{state.city ? state.city.name + ' · ' : ''}{state.weatherTag}</span>
                <Button size="small" appearance="transparent" onClick={onWeather}>{state.city ? '更换城市' : '选择城市同步天气'}</Button>
              </>}
          </div>
          {state.customSkyAvailable && <div className="source-line">
            <strong>壁纸效果</strong>
            <Switch label="光影调色" checked={sc.custom_tint} onChange={(_, d) => postAction('setCustomEffects', { customTint: d.checked })} />
            <Switch label="天空云层" checked={sc.custom_sky} onChange={(_, d) => postAction('setCustomEffects', { customSky: d.checked })} />
          </div>}
          {/* Running Mode */}
          <div>
            <div className="ctrl-row-head">
              <span className="ctrl-label">运行模式</span>
              <Button
                size="small"
                appearance="transparent"
                style={{ minWidth: 'auto', padding: '0 4px', height: 22, color: 'var(--atm-accent-text)' }}
                onClick={() => postAction(sc.mode === 3 ? 'setMode' : 'resetLive', sc.mode === 3 ? { mode: 3, reshuffle: true } : {})}
              >
                {sc.mode === 3 ? '重新随机' : '恢复实时'}
              </Button>
            </div>
            <div className="f-segmented is-full">
              {MODES.map((m, i) => (
                <button
                  key={m}
                  className={`f-seg-btn${sc.mode === i ? ' is-active' : ''}`}
                  onClick={() => postAction('setMode', { mode: i })}
                >
                  {m}
                </button>
              ))}
            </div>
          </div>

          {/* 24h Continuous Solar Time Slider */}
          <div>
            <div className="ctrl-row-head">
              <span className="ctrl-label">光影时刻</span>
              <div style={{ display: 'inline-flex', alignItems: 'center', gap: 10 }}>
                <span
                  className="tabular"
                  style={{ fontSize: 13.5, fontWeight: 600, color: 'var(--atm-accent-text)' }}
                >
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
            <div className="time-ticks tabular">
              <span>00:00</span>
              <span>日出 06:00</span>
              <span>12:00</span>
              <span>日落 18:00</span>
              <span>23:45</span>
            </div>
          </div>

          {/* Season + Inline Frozen Water Toggle */}
          <div>
            <div className="ctrl-row-head">
              <span className="ctrl-label">季节</span>
              {state.supportsFrozen && sc.season === 4 ? (
                <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6, height: 22 }}>
                  <span className="f-caption">河面冻结</span>
                  <Switch
                    className="ctrl-inline-switch"
                    checked={sc.mode === 2 && sc.frozen_water}
                    label={sc.mode === 2 && sc.frozen_water ? '开' : '关'}
                    labelPosition="before"
                    onChange={(_, data) =>
                      postAction('setSeason', { season: 4, frozenWater: Boolean(data.checked) })
                    }
                  />
                </div>
              ) : (
                <span className="f-caption">
                  {state.supportsFrozen ? '切换至冬季可开启河面冻结' : '自动随日历推演'}
                </span>
              )}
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
        </div>
        </FloatingScroll>
      </div>

      {/* ==================== Lower Scrollable Pivot Workspace ==================== */}
      <div className="f-card workspace-card">
        <div className="workspace-pivot-bar">
          <TabList
            size="small"
            selectedValue={workspaceTab}
            onTabSelect={(_, data) => onWorkspaceTab(data.value as WorkspaceTab)}
          >
            <Tab value="library">壁纸库 ({state.library.length})</Tab>
            <Tab value="atmosphere">天气与精选</Tab>
            <Tab value="details">精细调整</Tab>
          </TabList>

          <div className="workspace-pivot-tools">
            {workspaceTab === 'library' && (
              <>
                <div className="f-segmented">
                  <button
                    className={`f-seg-btn${filter === 'all' ? ' is-active' : ''}`}
                    onClick={() => setFilter('all')}
                  >
                    全部
                  </button>
                  <button
                    className={`f-seg-btn${filter === 'installed' ? ' is-active' : ''}`}
                    onClick={() => setFilter('installed')}
                  >
                    已安装
                  </button>
                  <button
                    className={`f-seg-btn${filter === 'official' ? ' is-active' : ''}`}
                    onClick={() => setFilter('official')}
                  >
                    官方库
                  </button>
                </div>
                <span className="workspace-tools-divider" aria-hidden="true" />
                <Tooltip
                  content={state.catalogBusy ? '正在刷新壁纸库…' : '刷新壁纸库'}
                  relationship="label"
                >
                  <Button
                    className="workspace-tool-icon-btn"
                    size="small"
                    appearance="subtle"
                    disabled={state.catalogBusy}
                    icon={state.catalogBusy ? <Spinner size="extra-tiny" /> : <ArrowSync16Regular />}
                    aria-label="刷新壁纸库"
                    onClick={() => postAction('refreshCatalog')}
                  />
                </Tooltip>
                <Menu positioning="below-end">
                  <MenuTrigger disableButtonEnhancement>
                    <MenuButton
                      className="workspace-tool-btn"
                      size="small"
                      icon={<Add16Regular />}
                    >
                      添加壁纸
                    </MenuButton>
                  </MenuTrigger>
                  <MenuPopover>
                    <MenuList>
                      <MenuItem
                        icon={<Image16Regular />}
                        onClick={() => {
                          (document.activeElement as HTMLElement | null)?.blur?.();
                          postAction('importCustomImage');
                        }}
                      >
                        新建自定义壁纸
                      </MenuItem>
                      <MenuItem
                        icon={<ArrowUpload16Regular />}
                        onClick={() => {
                          (document.activeElement as HTMLElement | null)?.blur?.();
                          postAction('importWallpaper');
                        }}
                      >
                        导入 .atmos 壁纸包
                      </MenuItem>
                    </MenuList>
                  </MenuPopover>
                </Menu>
                <ShelfNavButtons nav={libraryNav} label="翻页浏览壁纸库" />
              </>
            )}
            {workspaceTab === 'atmosphere' && (
              <>
                <span className="f-caption">
                  当前天气：{weatherTitle(sc, state.forecast, state.weatherTag)}
                </span>
                <Button
                  size="small"
                  appearance="transparent"
                  style={{ color: 'var(--atm-accent-text)' }}
                  onClick={() => postAction('randomPreset')}
                >
                  随机精选
                </Button>
              </>
            )}
            {workspaceTab === 'details' && (
              <span className="f-caption">月相仅夜间晴空可见 · 日期影响太阳高度</span>
            )}
          </div>
        </div>

        <FloatingScroll resetKey={workspaceTab}>
          <div className="workspace-body-pad">
            {workspaceTab === 'library' && (
              <div className="library-dual-rows">
                {/* Row 1: Horizontal Wallpaper Library Shelf */}
                <div className="h-shelf" role="region" aria-label="壁纸库列表">
                  <div ref={libraryTrackRef} className="h-shelf-track thumb-shelf">
                    {filteredLibrary.map((item) => {
                    const isLive = !activeScreen?.fallback && sameSceneId(item.id, state.livePackage);
                    const isPreview = state.hasCandidate && sameSceneId(item.id, sc.package);
                    const downloading = item.downloadDone !== null && item.downloadTotal !== null;
                    const pct = downloading
                      ? Math.min(
                          100,
                          Math.round(
                            ((item.downloadDone ?? 0) * 100) / Math.max(1, item.downloadTotal ?? 1),
                          ),
                        )
                      : 0;
                    const cardCls = isPreview
                      ? 'is-preview'
                      : isLive
                        ? 'is-live'
                        : '';
                    return (
                      <div
                        key={item.id}
                        data-scene={item.id}
                        className={`thumb-item ${cardCls}${downloading ? ' is-downloading' : ''}`}
                        tabIndex={0}
                        onClick={() => handleCardClick(item)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter' || e.key === ' ') {
                            e.preventDefault();
                            handleCardClick(item);
                          }
                        }}
                      >
                        <div className="thumb-media">
                          {coverUrl(item.id, state.coverRev, activeScreen?.systemVersion) && (
                            <img
                              className="thumb-img"
                              src={coverUrl(item.id, state.coverRev, activeScreen?.systemVersion)}
                              alt={item.name}
                              loading="lazy"
                            />
                          )}
                          {isPreview ? (
                            <span className="thumb-corner-badge is-caution">预览中</span>
                          ) : item.updateAvailable && !downloading ? (
                            <span
                              className="thumb-corner-badge is-caution tabular"
                              onClick={(e) => {
                                e.stopPropagation();
                                postAction('downloadWallpaper', { id: item.id });
                              }}
                              title={`点击升级到 v${item.latestVersion}`}
                            >
                              <ArrowDownload16Regular style={{ width: 12, height: 12 }} />
                              可升级 v{item.latestVersion}
                            </span>
                          ) : isLive ? (
                            <span className="thumb-corner-badge is-accent">
                              <Checkmark12Regular />
                              使用中
                            </span>
                          ) : !item.installed && !downloading ? (
                            <span className="thumb-corner-badge tabular">
                              <ArrowDownload16Regular style={{ width: 12, height: 12 }} />
                              {formatBytes(item.size) || '官方'}
                            </span>
                          ) : null}

                          {item.id !== '@system' && <div
                            className="thumb-more-wrap"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <Menu positioning="below-end">
                              <MenuTrigger disableButtonEnhancement>
                                <button className="thumb-more-btn" aria-label="更多操作">
                                  <MoreHorizontal16Regular />
                                </button>
                              </MenuTrigger>
                              <MenuPopover>
                                <MenuList>
                                  <MenuItem
                                    icon={item.installed ? <FullScreenMaximize16Regular /> : <ArrowDownload16Regular />}
                                    onClick={() => handleCardClick(item)}
                                  >
                                    {item.installed ? '预览此壁纸' : '下载场景包'}
                                  </MenuItem>
                                  {item.installed && item.updateAvailable && !downloading && (
                                    <MenuItem
                                      icon={<ArrowDownload16Regular />}
                                      onClick={() => postAction('downloadWallpaper', { id: item.id })}
                                    >
                                      升级到 v{item.latestVersion}
                                    </MenuItem>
                                  )}
                                  <MenuItem
                                    icon={<Info16Regular />}
                                    onClick={() => setDetailScene(item)}
                                  >
                                    属性与规格
                                  </MenuItem>
                                  {item.editable && <>
                                    <MenuItem onClick={() => setEditScene(item)}>编辑作品</MenuItem>
                                    <MenuItem onClick={() => postAction('exportWorkshop',{id:item.id})}>导出作品</MenuItem>
                                  </>}
                                  {item.installed && item.removable && (
                                    <>
                                      <MenuDivider />
                                      <MenuItem
                                        icon={<Delete16Regular style={{ color: '#C42B1C' }} />}
                                        style={{ color: '#C42B1C' }}
                                        onClick={() => setRemoveScene(item)}
                                      >
                                        移除本地文件
                                      </MenuItem>
                                    </>
                                  )}
                                </MenuList>
                              </MenuPopover>
                            </Menu>
                          </div>}

                          {downloading && (
                            <div className="thumb-dl-layer">
                              <span className="tabular">正在下载 {pct}%（点击取消）</span>
                              <div className="fluent-progress">
                                <div className="fluent-progress-fill" style={{ width: `${pct}%` }} />
                              </div>
                            </div>
                          )}
                        </div>

                        <div className="thumb-footer">
                          <span className="thumb-name">{item.name}</span>
                          <span className="thumb-meta tabular">
                            {item.id === '@system' ? '系统' : item.installed
                              ? item.updateAvailable
                                ? `v${item.version} → v${item.latestVersion}`
                                : item.customImage
                                    ? '自定义'
                                    : item.official
                                      ? `官方 v${item.version}`
                                      : `本地 v${item.version}`
                              : `v${item.version} · 点击下载`}
                          </span>
                        </div>
                      </div>
                    );
                  })}
                  </div>
                </div>

                {/* Row 2: Horizontal Favorites Shelf */}
                <div className="fav-shelf-section">
                  <div className="fav-shelf-head">
                    <div className="fav-shelf-title-wrap">
                      <span className="ctrl-label">我的收藏</span>
                      <span className="f-caption tabular">{state.favorites.length}</span>
                    </div>
                    <div className="fav-shelf-actions">
                      {!state.hasCandidate && (
                        <Button
                          size="small"
                          appearance="transparent"
                          style={{
                            minWidth: 'auto',
                            padding: '0 4px',
                            height: 22,
                            color: 'var(--atm-accent-text)',
                          }}
                          icon={faved ? <Heart16Filled style={{ color: '#C42B1C' }} /> : <Add16Regular />}
                          onClick={() => postAction('toggleFavorite')}
                        >
                          {faved ? '移出当前收藏' : '收藏当前氛围'}
                        </Button>
                      )}
                      <ShelfNavButtons nav={favNav} label="翻页浏览我的收藏" />
                    </div>
                  </div>

                  <div className="h-shelf" role="region" aria-label="我的收藏列表">
                    <div ref={favTrackRef} className="h-shelf-track fav-shelf">
                      {state.favorites.map((fav, idx) => {
                      const meta = state.library.find((x) => sameSceneId(x.id, fav.package));
                      const name = meta?.name ?? fav.package;
                      const isCur = sceneEqual(fav, sc);
                      return (
                        <div
                          key={idx}
                          className={`fav-item${isCur ? ' is-active' : ''}`}
                          onClick={() => postAction('applyFavorite', { index: idx })}
                        >
                          {coverUrl(fav.package, state.coverRev, activeScreen?.systemVersion) ? (
                            <img src={coverUrl(fav.package, state.coverRev, activeScreen?.systemVersion)} alt={name} />
                          ) : (
                            <div className="fav-thumb-fallback" />
                          )}
                          <div className="fav-info">
                            <div className="fav-title">
                              {name} · {seasonTitle(fav.season, fav.frozen_water, true)}
                            </div>
                            <div className="f-caption tabular fav-sub">
                              {fav.kind === 0 ? '自动天气' : WEATHER_NAMES[fav.kind] ?? '晴朗'} ·{' '}
                              {formatHour(fav.hour)}
                            </div>
                          </div>
                          <Tooltip content="移除此收藏" relationship="label">
                            <Button
                              size="small"
                              appearance="subtle"
                              icon={<Delete16Regular />}
                              onClick={(e) => {
                                e.stopPropagation();
                                postAction('removeFavorite', { index: idx });
                              }}
                              aria-label="移除收藏"
                            />
                          </Tooltip>
                        </div>
                      );
                    })}
                    {!state.hasCandidate && !faved && (
                      <button
                        type="button"
                        className={`fav-add-tile${state.favorites.length === 0 ? ' is-wide' : ''}`}
                        onClick={() => postAction('toggleFavorite')}
                      >
                        <span className="fav-add-icon">
                          <Add16Regular />
                        </span>
                        <span className="fav-add-copy">
                          <span className="fav-add-title">收藏当前氛围</span>
                          <span className="f-caption">
                            {state.favorites.length === 0
                              ? '保存当前壁纸、光影与天气组合，随时一键恢复'
                              : `${state.packageName} · ${seasonTitle(sc.season, sc.frozen_water, state.supportsFrozen)}`}
                          </span>
                        </span>
                      </button>
                    )}
                    </div>
                  </div>
                </div>
              </div>
            )}

            {workspaceTab === 'atmosphere' && atmosphereContent}

            {workspaceTab === 'details' && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
                <div>
                  <div className="ctrl-label" style={{ marginBottom: 6 }}>
                    月相形态
                  </div>
                  <div className="moon-row">
                    {MOON_PHASES.map((m) => {
                      const active =
                        (m.value === null && sc.phase === null) ||
                        (m.value !== null && sc.phase !== null && Math.abs(m.value - sc.phase) < 0.02);
                      return (
                        <button
                          key={m.label}
                          className={`moon-cell${active ? ' is-active' : ''}`}
                          onClick={() => postAction('setPhase', { phase: m.value })}
                        >
                          <MoonDisc phase={m.value} />
                          <span>{m.label}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 16 }}>
                  <div>
                    <div className="ctrl-label" style={{ marginBottom: 6 }}>
                      {sc.mode === 1 ? '四季流转速度' : sc.mode === 3 ? '随机切换间隔' : '模拟一天播放速度'}
                    </div>
                    <div className="f-segmented is-full">
                      {cycleOpts.map(([val, lbl]) => (
                        <button
                          key={String(val)}
                          className={`f-seg-btn${sc.day === val ? ' is-active' : ''}`}
                          onClick={() => postAction('setCycle', { day: val })}
                        >
                          {lbl}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div>
                    <div className="ctrl-label" style={{ marginBottom: 6 }}>
                      模拟天文日期
                    </div>
                    <div style={{ display: 'flex', gap: 8 }}>
                      <input
                        type="date"
                        className="native-date-input tabular"
                        style={{ flex: 1 }}
                        value={dateDraft}
                        onChange={(e) => {
                          setDateDraft(e.target.value);
                          postAction('setDate', { date: e.target.value });
                        }}
                      />
                      <Button
                        disabled={!dateDraft}
                        onClick={() => {
                          setDateDraft('');
                          postAction('setDate', { date: '' });
                        }}
                      >
                        恢复自动
                      </Button>
                    </div>
                  </div>
                </div>

                <div>
                  <div className="ctrl-row-head" style={{ marginBottom: 6 }}>
                    <span className="ctrl-label">雨天玻璃水珠</span>
                    <span className="f-caption">
                      当前场景默认：
                      {state.sceneEffects?.glassDrops === 'mask'
                        ? '仅限窗面'
                        : state.sceneEffects?.glassDrops === 'off'
                          ? '关闭'
                          : '全屏镜头'}
                    </span>
                  </div>
                  <div className="f-segmented is-full">
                    {(
                      [
                        ['auto', '跟随场景'],
                        ...(state.sceneHasWeatherMask || state.sceneHasGlassMask
                          ? ([['mask', '仅限窗面']] as const)
                          : []),
                        ['fullscreen', '全屏镜头'],
                        ['off', '关闭'],
                      ] as const
                    ).map(([mode, label]) => (
                      <button
                        key={mode}
                        className={`f-seg-btn${(sc.glass_drops ?? 'auto') === mode ? ' is-active' : ''}`}
                        onClick={() => postAction('setCustomEffects', { glassDrops: mode })}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            )}
          </div>
        </FloatingScroll>
      </div>

      {/* Scene Detail ContentDialog */}
      <Dialog
        open={Boolean(detailScene)}
        onOpenChange={(_, data) => {
          if (!data.open) setDetailScene(null);
        }}
      >
        <DialogSurface>
          <DialogBody>
            <DialogTitle>{detailScene?.name} · 场景属性</DialogTitle>
            <DialogContent>
              {detailScene?.description && <p style={{ margin: '0 0 8px' }}>{detailScene.description}</p>}
              <dl className="dialog-kv">
                <dt>场景 ID</dt>
                <dd>{detailScene?.id}</dd>
                <dt>来源</dt>
                <dd>
                  {detailScene?.customImage
                      ? '自定义单图场景'
                      : detailScene?.official
                        ? '官方场景库'
                        : '本地导入'}
                </dd>
                <dt>版本</dt>
                <dd className="tabular">
                  {detailScene && detailScene.version > 0
                    ? detailScene.updateAvailable
                      ? `v${detailScene.version}（可升级至 v${detailScene.latestVersion}）`
                      : `v${detailScene.version}`
                    : '—'}
                </dd>
                <dt>体积</dt>
                <dd className="tabular">{detailScene && detailScene.size > 0 ? formatBytes(detailScene.size) : '—'}</dd>
              </dl>
            </DialogContent>
            <DialogActions>
              {detailScene?.installed && detailScene?.updateAvailable && (
                <Button
                  appearance="secondary"
                  icon={<ArrowDownload16Regular />}
                  onClick={() => {
                    postAction('downloadWallpaper', { id: detailScene.id });
                    setDetailScene(null);
                  }}
                >
                  升级到 v{detailScene.latestVersion}
                </Button>
              )}
              <Button appearance="primary" onClick={() => setDetailScene(null)}>
                关闭
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>

      {/* Confirm Remove ContentDialog */}
      <Dialog
        open={Boolean(removeScene)}
        onOpenChange={(_, data) => {
          if (!data.open) setRemoveScene(null);
        }}
      >
        <DialogSurface>
          <DialogBody>
            <DialogTitle>移除本地壁纸「{removeScene?.name}」？</DialogTitle>
            <DialogContent>
              将移除本地场景包。受影响的显示器和收藏将改用系统壁纸，保留天气与时间设置。
              {removeScene && <p>
                显示器 {state.screens.map((s, i) => sameSceneId(s.packageId, removeScene.id) ? i + 1 : null).filter(Boolean).join('、') || '无'}
                {' · '}收藏 {state.favorites.filter(f => sameSceneId(f.package, removeScene.id)).length} 项
              </p>}
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => setRemoveScene(null)}>
                取消
              </Button>
              <Button
                appearance="primary"
                onClick={() => {
                  if (removeScene) postAction('removeWallpaper', { id: removeScene.id });
                  setRemoveScene(null);
                }}
              >
                确认移除
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>

      {/* Confirm Edit Custom Wallpaper ContentDialog */}
      <Dialog
        open={Boolean(editScene)}
        onOpenChange={(_, data) => {
          if (!data.open) setEditScene(null);
        }}
      >
        <DialogSurface>
          <DialogBody>
            <DialogTitle>编辑自定义壁纸「{editScene?.name}」？</DialogTitle>
            <DialogContent>
              将进入「自定义壁纸」页编辑本机创建的作品；保存并应用后，会直接更新引用该作品的屏幕及收藏。
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => setEditScene(null)}>
                取消
              </Button>
              <Button
                appearance="primary"
                onClick={() => {
                  if (editScene) postAction('editWorkshop', { id: editScene.id });
                  setEditScene(null);
                }}
              >
                开始编辑
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
  );
};
