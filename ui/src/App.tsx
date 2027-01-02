import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Button,
  FluentProvider,
  Switch,
  Menu,
  MenuDivider,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  Tab,
  TabList,
  Theme,
  webLightTheme,
} from '@fluentui/react-components';
import {
  Checkmark16Regular,
  ChevronDown16Regular,
  Desktop20Regular,
  Image20Regular,
  ImageEdit20Regular,
  Layer20Regular,
  Pause16Regular,
  Play16Regular,
  Settings20Regular,
  WeatherPartlyCloudyDay20Regular,
} from '@fluentui/react-icons';
import brandMark from './assets/brand-mark.svg';
import { DEV_MOCK_STATE, coverUrl, isWebViewHost, postAction, subscribeState } from './bridge';
import { FloatingScroll } from './components/FloatingScroll';
import { CityInfo, MainTab, UiState, WorkspaceTab, seasonTitle, weatherTitle } from './types';
import { WallpaperStudio } from './components/WallpaperStudio';
import { WorkshopPage } from './components/WorkshopPage';
import { CitySearch, WeatherPage } from './components/WeatherPage';
import { SettingsPage } from './components/SettingsPage';

const win11Theme: Theme = {
  ...webLightTheme,
  fontFamilyBase: '"Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", sans-serif',
  colorBrandBackground: '#0067C0',
  colorBrandBackgroundHover: '#1975C5',
  colorBrandBackgroundPressed: '#3183CA',
  colorBrandForeground1: '#005FB8',
  colorBrandForeground2: '#0067C0',
  colorCompoundBrandStroke: '#0067C0',
  colorCompoundBrandStrokeHover: '#1975C5',
  colorCompoundBrandStrokePressed: '#3183CA',
  colorCompoundBrandBackground: '#0067C0',
  colorCompoundBrandBackgroundHover: '#1975C5',
  colorCompoundBrandBackgroundPressed: '#3183CA',
};

export const App: React.FC = () => {
  const [state, setState] = useState<UiState>(DEV_MOCK_STATE);
  const [hasRealState, setHasRealState] = useState<boolean>(() => !isWebViewHost());
  const [tab, setTab] = useState<MainTab>('wallpaper');
  const [workspaceTab, setWorkspaceTab] = useState<WorkspaceTab>('library');
  const [effects, setEffects] = useState(false);
  const explore = useRef(false);
  const setup = Boolean(state.onboarding || state.settingsError);
  const activeScreen = state.screens[state.activeMonitorIndex] ?? state.screens[0];
  useEffect(() => {
    setEffects(false);
    explore.current = false;
  }, [state.resumeSeq]);
  useEffect(() => {
    if (!setup && explore.current) {
      explore.current = false;
      requestAnimationFrame(() => document.querySelector<HTMLElement>('[data-scene="mountain"]')?.focus());
    }
  }, [setup]);
  const [fullscreen, setFullscreen] = useState(false);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [toastText, setToastText] = useState('');
  const [toastVisible, setToastVisible] = useState(false);

  const previewSlotRef = useRef<HTMLDivElement | null>(null);
  const fsSlotRef = useRef<HTMLDivElement | null>(null);
  const lastToastSeqRef = useRef(0);
  const toastTimerRef = useRef<number | null>(null);
  const sentFirstPaintRef = useRef(false);
  const prevWorkshopRef = useRef(false);

  useEffect(() => {
    const active = Boolean(state.workshop);
    if (active && !prevWorkshopRef.current) {
      setTab('workshop');
    }
    prevWorkshopRef.current = active;
  }, [Boolean(state.workshop)]);

  useEffect(
    () =>
      subscribeState((next) => {
        setState(next);
        setHasRealState(true);
      }),
    [],
  );

  useEffect(() => {
    if (state.toastSeq > lastToastSeqRef.current && state.toastMessage) {
      lastToastSeqRef.current = state.toastSeq;
      setToastText(state.toastMessage);
      setToastVisible(true);
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
      toastTimerRef.current = window.setTimeout(() => setToastVisible(false), 2000);
    }
  }, [state.toastSeq, state.toastMessage]);

  const scopeLabel = useMemo(() => {
    if (state.screens.length > 1 && !state.independent) return '全部屏幕';
    return `显示器 ${state.activeMonitorIndex + 1}`;
  }, [state.screens.length, state.independent, state.activeMonitorIndex]);

  // Synchronize the exact physical pixel rectangle of the single D3D11 live preview HWND
  const reportPreviewSlot = useCallback(() => {
    if (!hasRealState) return;
    const hasStage = tab === 'wallpaper' || (tab === 'workshop' && Boolean(state.workshop));
    const visible = setup ? effects && !state.settingsError : fullscreen || (hasStage && !dialogOpen);
    const el = fullscreen ? fsSlotRef.current : previewSlotRef.current;
    if (!visible || !el) {
      postAction('previewSlot', { visible: false, x: 0, y: 0, w: 0, h: 0, radius: 0 });
      return;
    }
    const r = el.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const aspect = activeScreen ? activeScreen.w / activeScreen.h : r.width / r.height;
    const w = Math.round(Math.min(r.width, r.height * aspect) * dpr);
    const h = Math.round(Math.min(r.height, r.width / aspect) * dpr);
    if (w < 8 || h < 8) {
      postAction('previewSlot', { visible: false, x: 0, y: 0, w: 0, h: 0, radius: 0 });
      return;
    }
    postAction('previewSlot', {
      visible: true,
      x: Math.round((r.left + r.width / 2) * dpr - w / 2),
      y: Math.round((r.top + r.height / 2) * dpr - h / 2),
      w,
      h,
      radius: fullscreen ? 0 : Math.round(4 * dpr),
    });
  }, [hasRealState, tab, fullscreen, dialogOpen, Boolean(state.workshop), setup, effects, activeScreen?.w, activeScreen?.h, state.activeMonitorIndex]);

  // Atomic cold-start reveal: while parent HWND is DWM-cloaked with WS_VISIBLE=1,
  // wait for 2 real rAF compositor commits after real state renders before uncloaking.
  useEffect(() => {
    if (!hasRealState || sentFirstPaintRef.current) return;

    reportPreviewSlot();
    let raf1 = 0;
    let raf2 = 0;
    raf1 = requestAnimationFrame(() => {
      reportPreviewSlot();
      raf2 = requestAnimationFrame(() => {
        reportPreviewSlot();
        sentFirstPaintRef.current = true;
        postAction('firstPaint');
      });
    });
    return () => {
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
    };
  }, [hasRealState, reportPreviewSlot]);

  useEffect(() => {
    reportPreviewSlot();
    const raf = requestAnimationFrame(reportPreviewSlot);
    const el = fullscreen ? fsSlotRef.current : previewSlotRef.current;
    const ro = new ResizeObserver(reportPreviewSlot);
    if (el) ro.observe(el);
    window.addEventListener('resize', reportPreviewSlot);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      window.removeEventListener('resize', reportPreviewSlot);
    };
  }, [reportPreviewSlot, state.hasCandidate, state.windowMaximized, state.resumeSeq, Boolean(state.workshop)]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (setup) { if (e.key === 'Escape') postAction('windowClose'); return; }
      if (e.key === 'Escape') {
        if (fullscreen) {
          setFullscreen(false);
          return;
        }
        if (state.hasCandidate) {
          postAction('cancelDraft');
          return;
        }
      }
      const tag = (document.activeElement as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA') return;
      if (e.key === '1') setTab('wallpaper');
      if (e.key === '2') setTab('workshop');
      if (e.key === '3') setTab('weather');
      if (e.key === '4') setTab('settings');
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [fullscreen, state.hasCandidate, setup]);

  const liveMeta = state.library.find((x) => x.id === state.livePackage);
  const liveName = liveMeta?.name ?? state.livePackage;

  const dotClass = state.paused ? 'is-muted' : state.hasCandidate ? 'is-caution' : '';

  const onTitlebarDrag = (e: React.MouseEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest('button, [role="tab"], [role="menuitem"], input')) return;
    if (e.detail >= 2) {
      postAction('windowMaximize');
      return;
    }
    postAction('windowDrag');
  };

  const startResize = (edge: string) => (e: React.MouseEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    postAction('windowResize', { edge });
  };

  return (
    <FluentProvider theme={win11Theme} style={{ width: '100%', height: '100%' }}>
      <div className="app-root">
        {/* Native-feeling frameless resize hit edges (hidden when maximized or fullscreen) */}
        {!state.windowMaximized && !fullscreen && (
          <>
            <div className="win-resize-edge is-n" onMouseDown={startResize('n')} />
            <div className="win-resize-edge is-s" onMouseDown={startResize('s')} />
            <div className="win-resize-edge is-w" onMouseDown={startResize('w')} />
            <div className="win-resize-edge is-e" onMouseDown={startResize('e')} />
            <div className="win-resize-edge is-nw" onMouseDown={startResize('nw')} />
            <div className="win-resize-edge is-sw" onMouseDown={startResize('sw')} />
            <div className="win-resize-edge is-se" onMouseDown={startResize('se')} />
          </>
        )}
        {/* ==================== WinUI 3 48px Titlebar + 3-Entry Top Nav ==================== */}
        <header
          className="win-titlebar"
          onMouseDown={onTitlebarDrag}
        >
          <div className="titlebar-left">
            <div className="app-identity">
              <img src={brandMark} alt="Atmosphere" />
              <span className="app-identity-name">Atmosphere</span>
            </div>

            {!setup && <TabList
              selectedValue={tab}
              onTabSelect={(_, data) => {
                setToastVisible(false);
                setTab(data.value as MainTab);
              }}
            >
              <Tab value="wallpaper" icon={<Image20Regular />}>
                壁纸
              </Tab>
              <Tab value="workshop" icon={<ImageEdit20Regular />}>
                自定义壁纸
              </Tab>
              <Tab value="weather" icon={<WeatherPartlyCloudyDay20Regular />}>
                天气位置
              </Tab>
              <Tab value="settings" icon={<Settings20Regular />}>
                设置
              </Tab>
            </TabList>}
          </div>

          <div className="titlebar-drag-fill" />

          <div className="titlebar-right">
            <div className="titlebar-tools" style={setup ? {display:"none"} : undefined}>
              <Menu positioning="below-end">
                <MenuTrigger disableButtonEnhancement>
                  <Button
                    size="small"
                    icon={<span className={`dot ${dotClass}`} />}
                    iconPosition="before"
                  >
                    <span>{state.paused ? `${scopeLabel} (已暂停)` : scopeLabel}</span>
                    <ChevronDown16Regular style={{ marginLeft: 4 }} />
                  </Button>
                </MenuTrigger>
                <MenuPopover>
                  <MenuList>
                    {state.screens.length > 1 ? (
                      <>
                        <MenuItem
                          icon={<Layer20Regular />}
                          secondaryContent={!state.independent ? <Checkmark16Regular /> : undefined}
                          onClick={() => {
                            if (state.independent) postAction('setIndependent', { independent: false });
                          }}
                        >
                          全部屏幕（复制）
                        </MenuItem>
                        {state.screens.map((s, idx) => (
                          <MenuItem
                            key={s.id}
                            icon={<Desktop20Regular />}
                            secondaryContent={
                              state.independent && state.activeMonitorIndex === idx ? (
                                <Checkmark16Regular />
                              ) : undefined
                            }
                            onClick={() => {
                              if (!state.independent) postAction('setIndependent', { independent: true });
                              postAction('selectMonitor', { index: idx });
                            }}
                          >
                            显示器 {idx + 1} · {s.w}×{s.h}
                          </MenuItem>
                        ))}
                      </>
                    ) : (
                      <MenuItem icon={<Desktop20Regular />} secondaryContent={<Checkmark16Regular />}>
                        显示器 1
                      </MenuItem>
                    )}
                    <MenuDivider />
                    <MenuItem
                      icon={state.paused ? <Play16Regular /> : <Pause16Regular />}
                      onClick={() => postAction('togglePause')}
                    >
                      {state.paused ? '恢复全部屏幕' : '暂停全部屏幕'}
                    </MenuItem>
                  </MenuList>
                </MenuPopover>
              </Menu>
            </div>

            <div className="win-captions" aria-label="窗口控制">
              <button
                className="win-cap-btn"
                title="最小化"
                aria-label="最小化"
                onClick={() => postAction('windowMinimize')}
              >
                <svg viewBox="0 0 10 10" fill="none" stroke="currentColor">
                  <line x1="0" y1="5" x2="10" y2="5" />
                </svg>
              </button>
              <button
                className="win-cap-btn"
                title={state.windowMaximized ? '向下还原' : '最大化'}
                aria-label={state.windowMaximized ? '向下还原' : '最大化'}
                onClick={() => postAction('windowMaximize')}
              >
                {state.windowMaximized ? (
                  <svg viewBox="0 0 10 10" fill="none" stroke="currentColor">
                    <rect x="0.8" y="2.6" width="6.6" height="6.6" rx="0.8" />
                    <path d="M2.6 2.6V1.4a.6.6 0 0 1 .6-.6h5.4a.6.6 0 0 1 .6.6v5.4a.6.6 0 0 1-.6.6H7.4" />
                  </svg>
                ) : (
                  <svg viewBox="0 0 10 10" fill="none" stroke="currentColor">
                    <rect x="0.6" y="0.6" width="8.8" height="8.8" rx="1" />
                  </svg>
                )}
              </button>
              <button
                className="win-cap-btn is-close"
                title="关闭到托盘"
                aria-label="关闭"
                onClick={() => postAction('windowClose')}
              >
                <svg viewBox="0 0 10 10" fill="none" stroke="currentColor">
                  <line x1="0.8" y1="0.8" x2="9.2" y2="9.2" />
                  <line x1="9.2" y1="0.8" x2="0.8" y2="9.2" />
                </svg>
              </button>
            </div>
          </div>
        </header>

        {/* ==================== Main Content Area ==================== */}
        <main className="app-body">
          {setup ? <Setup key={state.resumeSeq} state={state} effects={effects} onEffects={setEffects} preview={previewSlotRef} onExplore={() => { explore.current = true; setTab('wallpaper'); setWorkspaceTab('library'); }} /> : <>
          {tab === 'wallpaper' && (
            <WallpaperStudio
              state={state}
              onWeather={() => setTab('weather')}
              workspaceTab={workspaceTab}
              onWorkspaceTab={setWorkspaceTab}
              previewSlotRef={previewSlotRef}
              onOpenFullscreen={() => setFullscreen(true)}
              onDialogOpenChange={setDialogOpen}
            />
          )}
          {tab === 'workshop' && (
            <WorkshopPage
              state={state}
              previewSlotRef={previewSlotRef}
              onOpenFullscreen={() => setFullscreen(true)}
              onDialogOpenChange={setDialogOpen}
            />
          )}
          {tab === 'weather' && (
            <WeatherPage
              state={state}
              scopeLabel={scopeLabel}
              onGoAtmosphere={() => {
                setWorkspaceTab('atmosphere');
                setTab('wallpaper');
              }}
            />
          )}
          {tab === 'settings' && <SettingsPage state={state} />}

          {/* Docked WinUI 3 Preview Draft InfoBar */}
          {state.hasCandidate && (
            <div className="fluent-infobar" role="status" aria-live="polite">
              <div className="infobar-left">
                <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true" style={{ flexShrink: 0 }}>
                  <circle cx="8" cy="8" r="7.5" fill="#9D5D00" />
                  <rect x="7.3" y="4.2" width="1.4" height="4.6" rx="0.7" fill="#FFFFFF" />
                  <circle cx="8" cy="11.1" r="0.85" fill="#FFFFFF" />
                </svg>
                <span>
                  {state.loading
                    ? state.applying
                      ? `正在将「${state.packageName}」应用到${scopeLabel}…`
                      : `正在加载「${state.packageName}」预览…`
                    : `正在预览「${state.packageName}」— 当前桌面仍显示「${liveName}」`}
                </span>
              </div>
              <div className="infobar-actions">
                {((state.workshop && tab !== 'workshop') || (!state.workshop && tab !== 'wallpaper')) && (
                  <Button size="small" onClick={() => setTab(state.workshop ? 'workshop' : 'wallpaper')}>
                    {state.workshop ? '返回自定义壁纸' : '返回预览工作台'}
                  </Button>
                )}
                <Button size="small" onClick={() => postAction('cancelDraft')}>
                  取消
                </Button>
                <Button
                  size="small"
                  appearance="primary"
                  disabled={state.loading}
                  onClick={() => postAction('applyDraft')}
                >
                  应用到{scopeLabel}
                </Button>
              </div>
            </div>
          )}
          </>}
        </main>

        {/* Fullscreen Live Preview Overlay */}
        {fullscreen && (
          <div className="fs-overlay">
            <div ref={fsSlotRef} className="fs-slot">
              {coverUrl(state.scene.package, state.coverRev, activeScreen?.systemVersion) && (
                <img
                  className="preview-fallback-img"
                  src={coverUrl(state.scene.package, state.coverRev, activeScreen?.systemVersion)}
                  alt={state.packageName}
                />
              )}
            </div>
            <div className="fs-bar">
              <div>
                <strong>{state.packageName}</strong>
                <span style={{ marginLeft: 10, opacity: 0.72 }} className="tabular">
                  {scopeLabel}
                  {activeScreen ? ` · ${activeScreen.w} × ${activeScreen.h}` : ''} ·{' '}
                  {seasonTitle(state.scene.season, state.scene.frozen_water, state.supportsFrozen)} ·{' '}
                  {weatherTitle(state.scene, state.forecast, state.weatherTag)}
                </span>
              </div>
              <Button
                size="small"
                style={{
                  background: 'rgba(255,255,255,0.14)',
                  color: '#FFFFFF',
                  borderColor: 'rgba(255,255,255,0.22)',
                }}
                onClick={() => setFullscreen(false)}
              >
                退出预览 (Esc)
              </Button>
            </div>
          </div>
        )}

        {/* Restrained Native Toast */}
        {toastVisible && toastText && (
          <div className={`f-toast${state.hasCandidate ? ' has-draft' : ''}`} role="status">
            {toastText}
          </div>
        )}
      </div>
    </FluentProvider>
  );
};

const recommended = { tint: true, sky: false, icons: true, taskbar: true };

function Setup({ state, effects, onEffects, preview, onExplore }: {
  state: UiState;
  effects: boolean;
  onEffects: (value: boolean) => void;
  preview: React.RefObject<HTMLDivElement | null>;
  onExplore: () => void;
}) {
  const [draft, setDraft] = useState(recommended);
  const [city, setCity] = useState<CityInfo | null>(null);
  const [confirm, setConfirm] = useState(false);
  const screen = state.screens[state.activeMonitorIndex];
  const src = coverUrl('@system', state.coverRev, screen?.systemVersion);
  const image = src && <img className="preview-fallback-img" src={src} alt="当前 Windows 壁纸" />;
  const error = screen?.systemError && <div role="status">暂时无法读取系统壁纸 <Button size="small" onClick={() => postAction('retrySource')}>重试</Button></div>;
  const finish = (defaults = false) => postAction('completeOnboarding', { ...(defaults ? recommended : draft), city: defaults ? null : city });
  if (state.settingsError) return <section className="welcome">
    <h1>暂时无法读取设置</h1>
    <p>已保留原文件，暂时跟随系统壁纸。恢复默认设置会覆盖原配置。</p>
    <div><Button appearance="primary" onClick={() => postAction('recoverSettings', { reset: false })}>重试读取</Button>
    <Button onClick={() => confirm ? postAction('recoverSettings', { reset: true }) : setConfirm(true)}>{confirm ? '确认覆盖原配置' : '恢复默认设置'}</Button></div>
  </section>;
  if (!effects) return <section className="welcome" role="dialog" aria-labelledby="welcome-title">
    <h1 id="welcome-title">欢迎使用 Atmosphere</h1>
    <p>让桌面跟着时间与天气变化</p>
    <div className="welcome-grid">
      <article className="f-card">
        <h2>使用我的壁纸 <small>推荐</small></h2>
        <div className="welcome-image">{image}</div>
        {error || <p>保留当前壁纸，在 Windows 换图时自动跟随。</p>}
        <Button appearance="primary" onClick={() => { onEffects(true); postAction('previewOnboarding', draft); }}>设置效果</Button>
      </article>
      <article className="f-card">
        <h2>探索官方场景</h2>
        <div className="welcome-image collage">{state.library.filter(x => x.official).slice(0,4).map(x =>
          <img key={x.id} src={coverUrl(x.id, state.coverRev) || undefined} alt={x.name} />)}</div>
        <p>按需下载，预览后再应用。</p>
        <Button onClick={() => { onExplore(); finish(true); }}>浏览场景</Button>
      </article>
    </div>
    <Button appearance="transparent" onClick={() => finish(true)}>使用推荐设置直接开始</Button>
  </section>;
  const toggle = (key: keyof typeof draft, label: string) => <Switch label={label} checked={draft[key]} onChange={(_, data) => {
    const next = { ...draft, [key]: data.checked };
    setDraft(next);
    if (key === 'sky' || key === 'tint') postAction('previewOnboarding', next);
  }} />;
  return <section className="setup-effects">
    <header><h1>设置你的桌面氛围</h1><span>第 2 步，共 2 步</span></header>
    <div className="setup-columns">
      <article className="f-card setup-monitor">
        <strong>显示器 {state.activeMonitorIndex + 1} · 预览</strong>
        <div ref={preview} className="welcome-image">{image}</div>
        {error || <span className="f-caption">桌面互动应用后在真实桌面可见。</span>}
      </article>
      <FloatingScroll className="f-card">
        <div className="setup-options">
          <strong>壁纸效果</strong>
          {toggle('tint', '原图光影调色')}
          {toggle('sky', '天空与云层特效')}
          <span className="f-caption">天空特效覆盖画面上部，适合天空开阔的图片。</span>
          <strong>桌面互动 · 所有显示器</strong>
          {toggle('icons', '桌面图标天气')}
          {toggle('taskbar', '任务栏天气融合')}
          <strong>天气位置 · 选填</strong>
          <CitySearch state={state} onSelect={i => setCity(state.cityResults[i])} />
          {city ? <Button appearance="transparent" onClick={() => setCity(null)}>{city.name} · 清除</Button> : <span className="f-caption">{state.netStatus || '可跳过，先使用离线模拟。'}</span>}
        </div>
      </FloatingScroll>
    </div>
    <footer><Button onClick={() => onEffects(false)}>上一步</Button><Button appearance="primary" onClick={() => finish()}>完成并开始</Button></footer>
  </section>;
}
