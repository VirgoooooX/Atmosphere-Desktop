import React, { useState } from 'react';
import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Spinner,
  Switch,
} from '@fluentui/react-components';
import {
  ArrowSync20Regular,
  BatteryCharge20Regular,
  Color20Regular,
  Desktop20Regular,
  Grid20Regular,
  Layer20Regular,
  PanelBottom20Regular,
  Pause20Regular,
  Play20Regular,
  Power20Regular,
  ResizeLarge20Regular,
  TopSpeed20Regular,
} from '@fluentui/react-icons';
import brandMark from '../assets/brand-mark.svg';
import { UiState } from '../types';
import { coverUrl, postAction } from '../bridge';
import { FloatingScroll } from './FloatingScroll';

interface SettingsPageProps {
  state: UiState;
}

export const SettingsPage: React.FC<SettingsPageProps> = ({ state }) => {
  const [showLicenses, setShowLicenses] = useState(false);
  const [showChangelog, setShowChangelog] = useState(false);
  const [confirmMergeCopy, setConfirmMergeCopy] = useState(false);

  const screens = state.screens;
  const multi = screens.length > 1;
  const effectiveCap = state.battery && !state.batteryFull ? Math.min(state.fps, 30) : state.fps;

  return (
    <FloatingScroll resetKey="settings">
      <div className="page-shell">
        <div className="f-section-head is-first">
          <h2 className="f-section-title">显示器与播放</h2>
          <span className="f-caption">
            {multi ? '点击显示器卡片以切换当前调控目标' : '单显示器'}
          </span>
        </div>

        <div className={`monitors-row${screens.length <= 1 ? ' is-single' : ''}`}>
          {screens.map((s, idx) => {
            const selected = idx === state.activeMonitorIndex;
            const dCls =
              s.reason === '播放中'
                ? ''
                : s.reason === '窗口遮挡'
                  ? 'is-caution'
                  : 'is-muted';
            return (
              <div
                key={s.id}
                className={`mon-card${selected && multi ? ' is-selected' : ''}`}
                onClick={() => postAction('selectMonitor', { index: idx })}
              >
                <div className="mon-bezel">
                  {coverUrl(s.packageId, state.coverRev, s.systemVersion) && (
                    <img src={coverUrl(s.packageId, state.coverRev, s.systemVersion)} alt={s.name} />
                  )}
                </div>
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <strong style={{ fontSize: 14, fontWeight: 600 }}>显示器 {idx + 1}</strong>
                    {selected && multi && (
                      <span className="f-caption" style={{ color: 'var(--atm-accent-text)', fontWeight: 600 }}>
                        当前调控
                      </span>
                    )}
                  </div>
                  <div className="f-caption tabular" style={{ margin: '2px 0 6px' }}>
                    {s.w} × {s.h} · {s.name}
                  </div>
                  <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 12, color: 'var(--atm-text-secondary)' }}>
                    <span className={`dot ${dCls}`} />
                    <span>{s.reason}</span>
                  </div>
                </div>
              </div>
            );
          })}
        </div>

        <div className="f-stack" style={{ marginTop: 8 }}>
          <div className="f-setting-card">
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <Layer20Regular />
              </span>
              <div>
                <div className="f-setting-title">多屏配置模式</div>
                <div className="f-setting-desc">
                  {!multi
                    ? '接入第二块显示器后可选择复制或独立配置'
                    : state.independent
                      ? '每块显示器独立设置壁纸、季节、天气与时刻'
                      : '所有屏幕共用壁纸和环境，窗口遮挡时仍分别暂停'}
                </div>
              </div>
            </div>
            {multi ? (
              <div className="f-segmented">
                <button
                  className={`f-seg-btn${!state.independent ? ' is-active' : ''}`}
                  onClick={() => {
                    if (state.independent) setConfirmMergeCopy(true);
                  }}
                >
                  复制模式
                </button>
                <button
                  className={`f-seg-btn${state.independent ? ' is-active' : ''}`}
                  onClick={() => {
                    if (!state.independent) postAction('setIndependent', { independent: true });
                  }}
                >
                  独立配置
                </button>
              </div>
            ) : (
              <span className="f-caption">仅 1 块屏幕</span>
            )}
          </div>

          <div className="f-setting-card">
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <Desktop20Regular />
              </span>
              <div>
                <div className="f-setting-title">前台窗口遮挡策略</div>
                <div className="f-setting-desc">对所有显示器生效；推荐在遮挡时自动暂停以节省 GPU</div>
              </div>
            </div>
            <div className="f-segmented">
              <button
                className={`f-seg-btn${!state.always ? ' is-active' : ''}`}
                onClick={() => postAction('setAlways', { always: false })}
              >
                遮挡时暂停（推荐）
              </button>
              <button
                className={`f-seg-btn${state.always ? ' is-active' : ''}`}
                onClick={() => postAction('setAlways', { always: true })}
              >
                遮挡时继续
              </button>
            </div>
          </div>

          <div
            className="f-setting-card is-clickable"
            onClick={() => postAction('togglePause')}
          >
            <div className="f-setting-left">
              <span className="f-setting-icon">
                {state.paused ? <Play20Regular /> : <Pause20Regular />}
              </span>
              <div>
                <div className="f-setting-title">暂停全部屏幕</div>
                <div className="f-setting-desc">保留当前画面；锁屏、息屏或休眠时也会自动暂停</div>
              </div>
            </div>
            <div onClick={(e) => e.stopPropagation()}>
              <Switch
                checked={state.paused}
                label={state.paused ? '开' : '关'}
                labelPosition="before"
                onChange={() => postAction('togglePause')}
              />
            </div>
          </div>
        </div>

        <div className="f-section-head">
          <h2 className="f-section-title">性能与功耗</h2>
          <span className="f-caption">{state.battery ? '电池供电中' : '全局设置'}</span>
        </div>

        <div className="f-stack">
          <div className="f-setting-card">
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <TopSpeed20Regular />
              </span>
              <div>
                <div className="f-setting-title">帧率上限</div>
                <div className="f-setting-desc tabular">
                  当前上限 {effectiveCap} FPS{effectiveCap < state.fps ? ' · 电池限制生效' : ''}
                </div>
              </div>
            </div>
            <div className="f-segmented">
              {[15, 30, 60, 90, 120].map((fps) => (
                <button
                  key={fps}
                  className={`f-seg-btn tabular${state.fps === fps ? ' is-active' : ''}`}
                  onClick={() => postAction('setFps', { fps })}
                >
                  {fps}
                </button>
              ))}
            </div>
          </div>

          <div className="f-setting-card">
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <ResizeLarge20Regular />
              </span>
              <div>
                <div className="f-setting-title">天气特效比例</div>
                <div className="f-setting-desc">只调整云雾细节，壁纸始终以屏幕原生分辨率显示</div>
              </div>
            </div>
            <div className="f-segmented">
              {[50, 75, 100].map((scale) => (
                <button
                  key={scale}
                  className={`f-seg-btn tabular${state.scale === scale ? ' is-active' : ''}`}
                  onClick={() => postAction('setScale', { scale })}
                >
                  {scale}%
                </button>
              ))}
            </div>
          </div>

          <div
            className="f-setting-card is-clickable"
            onClick={() => postAction('setBatteryLimit', { limit: state.batteryFull })}
          >
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <BatteryCharge20Regular />
              </span>
              <div>
                <div className="f-setting-title">电池供电时限制至 30 FPS</div>
                <div className="f-setting-desc">接通电源后自动恢复所选帧率上限</div>
              </div>
            </div>
            <div onClick={(e) => e.stopPropagation()}>
              <Switch
                checked={!state.batteryFull}
                label={!state.batteryFull ? '开' : '关'}
                labelPosition="before"
                onChange={(_, data) => postAction('setBatteryLimit', { limit: Boolean(data.checked) })}
              />
            </div>
          </div>
        </div>

        <div className="f-section-head">
          <h2 className="f-section-title">桌面交互与系统</h2>
        </div>

        <div className="f-stack">
          <div
            className="f-setting-card is-clickable"
            onClick={() => postAction('setIconWeather', { enabled: !state.iconWeather })}
          >
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <Grid20Regular />
              </span>
              <div>
                <div className="f-setting-title">桌面图标天气</div>
                <div className="f-setting-desc">雨雪和霜露沿桌面图标轮廓边缘显现</div>
              </div>
            </div>
            <div onClick={(e) => e.stopPropagation()}>
              <Switch
                checked={state.iconWeather}
                label={state.iconWeather ? '开' : '关'}
                labelPosition="before"
                onChange={(_, data) => postAction('setIconWeather', { enabled: Boolean(data.checked) })}
              />
            </div>
          </div>

          <div
            className="f-setting-card is-clickable"
            onClick={() => postAction('setTaskbarWeather', { enabled: !state.taskbarWeather })}
          >
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <PanelBottom20Regular />
              </span>
              <div>
                <div className="f-setting-title">任务栏天气</div>
                <div className="f-setting-desc">任务栏在侧边时，特效自动移至屏幕底边</div>
              </div>
            </div>
            <div onClick={(e) => e.stopPropagation()}>
              <Switch
                checked={state.taskbarWeather}
                label={state.taskbarWeather ? '开' : '关'}
                labelPosition="before"
                onChange={(_, data) => postAction('setTaskbarWeather', { enabled: Boolean(data.checked) })}
              />
            </div>
          </div>

          <div
            className="f-setting-card is-clickable"
            onClick={() => postAction('setSyncAccent', { enabled: !state.syncAccent })}
          >
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <Color20Regular />
              </span>
              <div>
                <div className="f-setting-title">联动 Windows 主题色</div>
                <div className="f-setting-desc">跟随主屏取色，关闭联动或退出软件时恢复原色</div>
              </div>
            </div>
            <div onClick={(e) => e.stopPropagation()}>
              <Switch
                checked={state.syncAccent}
                label={state.syncAccent ? '开' : '关'}
                labelPosition="before"
                onChange={(_, data) => postAction('setSyncAccent', { enabled: Boolean(data.checked) })}
              />
            </div>
          </div>

          <div
            className="f-setting-card is-clickable"
            onClick={() => postAction('setAutorun', { enabled: !state.autorun })}
          >
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <Power20Regular />
              </span>
              <div>
                <div className="f-setting-title">开机自动启动</div>
                <div className="f-setting-desc">登录 Windows 后在系统托盘静默运行</div>
              </div>
            </div>
            <div onClick={(e) => e.stopPropagation()}>
              <Switch
                checked={state.autorun}
                label={state.autorun ? '开' : '关'}
                labelPosition="before"
                onChange={(_, data) => postAction('setAutorun', { enabled: Boolean(data.checked) })}
              />
            </div>
          </div>
        </div>

        <div className="f-section-head">
          <h2 className="f-section-title">关于</h2>
          <Button
            size="small"
            appearance="transparent"
            style={{ color: 'var(--atm-accent-text)' }}
            onClick={() => setShowLicenses(true)}
          >
            许可与署名
          </Button>
        </div>

        <div className="f-stack">
          <div className="f-setting-card">
            <div className="f-setting-left">
              <img src={brandMark} alt="Atmosphere" style={{ width: 28, height: 28 }} />
              <div>
                <div className="f-setting-title tabular">Atmosphere Desktop {state.version}</div>
                <div className="f-setting-desc">{state.updater.status || '已是最新版本'}</div>
              </div>
            </div>
            <div style={{ display: 'inline-flex', gap: 8 }}>
              {state.updater.detail && (
                <Button onClick={() => setShowChangelog(true)}>查看更新详情</Button>
              )}
              <Button
                appearance={state.updater.hasUpdate ? 'primary' : 'secondary'}
                disabled={state.updater.busy}
                icon={state.updater.busy ? <Spinner size="extra-tiny" /> : undefined}
                onClick={() => postAction('updateAction')}
              >
                {state.updater.button || '检查更新'}
              </Button>
            </div>
          </div>

          <div
            className="f-setting-card is-clickable"
            onClick={() => postAction('setAutoUpdate', { enabled: state.disableUpdateCheck })}
          >
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <ArrowSync20Regular />
              </span>
              <div>
                <div className="f-setting-title">自动检查更新</div>
                <div className="f-setting-desc">启动后及每天静默检查一次正式版</div>
              </div>
            </div>
            <div onClick={(e) => e.stopPropagation()}>
              <Switch
                checked={!state.disableUpdateCheck}
                label={!state.disableUpdateCheck ? '开' : '关'}
                labelPosition="before"
                onChange={(_, data) => postAction('setAutoUpdate', { enabled: Boolean(data.checked) })}
              />
            </div>
          </div>
        </div>

        {/* Confirm Merge to Copy Mode Dialog */}
        <Dialog open={confirmMergeCopy} onOpenChange={(_, data) => setConfirmMergeCopy(data.open)}>
          <DialogSurface>
            <DialogBody>
              <DialogTitle>切换到复制模式？</DialogTitle>
              <DialogContent>
                所有屏幕将统一使用「显示器 {state.activeMonitorIndex + 1}」当前的壁纸与环境设置。
              </DialogContent>
              <DialogActions>
                <Button appearance="secondary" onClick={() => setConfirmMergeCopy(false)}>
                  取消
                </Button>
                <Button
                  appearance="primary"
                  onClick={() => {
                    setConfirmMergeCopy(false);
                    postAction('setIndependent', { independent: false });
                  }}
                >
                  确认切换
                </Button>
              </DialogActions>
            </DialogBody>
          </DialogSurface>
        </Dialog>

        {/* Update Details Dialog */}
        <Dialog open={showChangelog} onOpenChange={(_, data) => setShowChangelog(data.open)}>
          <DialogSurface>
            <DialogBody>
              <DialogTitle>软件更新详情</DialogTitle>
              <DialogContent>
                <pre style={{ margin: 0, whiteSpace: 'pre-wrap', fontFamily: 'inherit', fontSize: 13 }}>
                  {state.updater.detail}
                </pre>
              </DialogContent>
              <DialogActions>
                <Button appearance="primary" onClick={() => setShowChangelog(false)}>
                  关闭
                </Button>
              </DialogActions>
            </DialogBody>
          </DialogSurface>
        </Dialog>

        {/* Licenses & Attribution Dialog */}
        <Dialog open={showLicenses} onOpenChange={(_, data) => setShowLicenses(data.open)}>
          <DialogSurface>
            <DialogBody>
              <DialogTitle>许可与署名</DialogTitle>
              <DialogContent>
                Atmosphere Desktop 为本地离线优先的动态壁纸播放器。完整第三方依赖许可可通过命令行运行{' '}
                <code>Atmosphere.exe --licenses</code> 查看。
                <dl className="dialog-kv">
                  <dt>程序版本</dt>
                  <dd className="tabular">Atmosphere Desktop {state.version}</dd>
                  <dt>壁纸目录</dt>
                  <dd>{state.scenesDir}</dd>
                  <dt>配置目录</dt>
                  <dd>%LOCALAPPDATA%\Atmosphere</dd>
                  <dt>气象服务</dt>
                  <dd>© Open-Meteo.com</dd>
                  <dt>运行架构</dt>
                  <dd>Rust · Win32 · Direct3D 11 · Fluent UI</dd>
                </dl>
              </DialogContent>
              <DialogActions>
                <Button appearance="primary" onClick={() => setShowLicenses(false)}>
                  确定
                </Button>
              </DialogActions>
            </DialogBody>
          </DialogSurface>
        </Dialog>
      </div>
    </FloatingScroll>
  );
};
