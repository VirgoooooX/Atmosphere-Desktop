import React, { useEffect, useRef, useState } from 'react';
import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Input,
  Spinner,
  Switch,
} from '@fluentui/react-components';
import {
  ArrowSync16Regular,
  Location20Regular,
  Options20Regular,
  Search16Regular,
  WeatherPartlyCloudyDay20Regular,
} from '@fluentui/react-icons';
import { MODES, UiState, WEATHER_NAMES, weatherTitle } from '../types';
import { postAction } from '../bridge';
import { FloatingScroll } from './FloatingScroll';

interface WeatherPageProps {
  state: UiState;
  scopeLabel: string;
  onGoAtmosphere: () => void;
}

export const WeatherPage: React.FC<WeatherPageProps> = ({
  state,
  scopeLabel,
  onGoAtmosphere,
}) => {
  const [manual, setManual] = useState(state.weatherManual);
  const [confirmClearFallback, setConfirmClearFallback] = useState(false);
  const city = state.city;
  const forecast = state.forecast;
  const follow = state.scene.kind === 0 && state.scene.mode === 0;
  const locationModeText = state.weatherManual
    ? '手动指定 · 全部屏幕共用'
    : state.declaredLocation
      ? `跟随场景位置 · ${state.packageName}`
      : '跟随场景 · 使用备用城市';

  return (
    <FloatingScroll resetKey="weather">
      <div className="page-shell">
        <div className="f-section-head is-first">
          <h2 className="f-section-title">实况气象</h2>
          <span className="f-caption">{locationModeText}</span>
        </div>

        <div className="f-card weather-summary-card">
          <div className="weather-main-left">
            <div className="weather-icon-plate">
              <WeatherPartlyCloudyDay20Regular style={{ width: 28, height: 28 }} />
            </div>
            <div>
              <div style={{ display: 'flex', alignItems: 'baseline', gap: 12, flexWrap: 'wrap' }}>
                <h1 style={{ margin: 0, fontSize: 18, fontWeight: 600 }}>
                  {city ? city.name : '尚未选择城市'}
                </h1>
                <span className="tabular" style={{ fontSize: 19, fontWeight: 600, color: 'var(--atm-accent-text)' }}>
                  {forecast
                    ? `${Math.round(forecast.temp)}°C · ${WEATHER_NAMES[(forecast.kind ?? 0) + 1] ?? '晴朗'}`
                    : city
                      ? '暂无有效预报'
                      : '离线模拟'}
                </span>
              </div>
              <div className="f-caption tabular" style={{ marginTop: 3 }}>
                {state.netStatus
                  ? state.netStatus
                  : city
                    ? `${city.latitude.toFixed(3)}°, ${city.longitude.toFixed(3)}° · ${city.timezone}${
                        forecast ? ` · ${forecast.ageMinutes} 分钟前更新` : ''
                      }${
                        state.supportsFrozen
                          ? state.frozenWater
                            ? ' · 河面已结冰'
                            : ' · 河面未结冰'
                          : ''
                      }`
                    : '当前场景未声明地理坐标；可搜索指定城市，或保持离线模拟'}
              </div>
            </div>
          </div>

          {city && (
            <Button
              disabled={state.netBusy}
              icon={state.netBusy ? <Spinner size="extra-tiny" /> : <ArrowSync16Regular />}
              onClick={() => postAction('refreshWeather')}
            >
              {state.netBusy ? '更新中' : '刷新预报'}
            </Button>
          )}
        </div>

        <div className="f-section-head">
          <h2 className="f-section-title">位置与数据源</h2>
        </div>

        <div className="f-stack">
          <div className="f-setting-card">
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <Location20Regular />
              </span>
              <div>
                <div className="f-setting-title">定位策略</div>
                <div className="f-setting-desc">
                  {state.weatherManual
                    ? '所有显示器统一使用手动指定的城市天气'
                    : '带地理坐标的场景自动获取当地实况；其余场景使用备用城市'}
                </div>
              </div>
            </div>
            <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
              {state.weatherManual ? (
                <Button onClick={() => { setManual(false); postAction('restoreSceneLocation'); }}>恢复跟随场景</Button>
              ) : state.fallbackCity ? (
                <Button onClick={() => setConfirmClearFallback(true)}>清除备用城市</Button>
              ) : (
                <span className="f-caption">跟随场景中</span>
              )}
            </div>
          </div>

          <div className="f-setting-card" style={{ overflow: 'visible' }}>
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <Search16Regular style={{ width: 18, height: 18 }} />
              </span>
              <div>
                <div className="f-setting-title">{manual || state.weatherManual ? '手动指定所有显示器的城市' : state.fallbackLocation ? '更换备用城市 · ' + state.fallbackLocation.name : '设置备用城市'}</div>
                <div className="f-setting-desc"><span>{manual || state.weatherManual ? '选中候选城市后覆盖所有场景的位置' : '用于系统壁纸和没有地点的场景'}</span>
                  {!state.weatherManual && <Button size="small" appearance="transparent" onClick={() => setManual(!manual)}>{manual ? '设置备用城市' : '手动指定所有显示器的城市'}</Button>}</div>
              </div>
            </div>
            <div style={{width:'48%'}}><CitySearch state={state} onSelect={index => postAction(manual || state.weatherManual ? 'selectCity' : 'setFallback', { index })} /></div>
          </div>

          {city && (
            <div
              className="f-setting-card is-clickable"
              onClick={() => postAction('setWeatherFollow', { follow: !follow })}
            >
              <div className="f-setting-left">
                <span className="f-setting-icon">
                  <WeatherPartlyCloudyDay20Regular />
                </span>
                <div>
                  <div className="f-setting-title">壁纸跟随实时预报天气</div>
                  <div className="f-setting-desc">
                    作用于 {scopeLabel} · 当前画面：{weatherTitle(state.scene, forecast, state.weatherTag)}（
                    {MODES[state.scene.mode]}）
                  </div>
                </div>
              </div>
              <div onClick={(e) => e.stopPropagation()}>
                <Switch
                  checked={follow}
                  label={follow ? '开' : '关'}
                  labelPosition="before"
                  onChange={(_, data) => postAction('setWeatherFollow', { follow: Boolean(data.checked) })}
                />
              </div>
            </div>
          )}

          <div className="f-setting-card">
            <div className="f-setting-left">
              <span className="f-setting-icon">
                <Options20Regular />
              </span>
              <div>
                <div className="f-setting-title">手动调整当前画面天气与季节</div>
                <div className="f-setting-desc">覆盖实时预报，返回壁纸工作台「天气与精选」即时调节</div>
              </div>
            </div>
            <Button onClick={onGoAtmosphere}>前往天气与精选</Button>
          </div>
        </div>

        <p className="f-caption" style={{ margin: '12px 2px 0' }}>
          Open-Meteo 提供天气与城市检索；实时天气约每 30 分钟更新。
          {state.supportsFrozen
            ? ' 河面冻融根据持续温度历史独立判断，与积雪和瞬时天气互不干扰。'
            : ' 积雪与玻璃水珠根据近 72 小时天气历史估算。'}
        </p>

        <Dialog
          open={confirmClearFallback}
          onOpenChange={(_, data) => setConfirmClearFallback(data.open)}
        >
          <DialogSurface>
            <DialogBody>
              <DialogTitle>清除备用城市？</DialogTitle>
              <DialogContent>
                未声明地理坐标的场景将改用离线模拟；已声明坐标的场景（如故宫角楼）不受影响。
              </DialogContent>
              <DialogActions>
                <Button appearance="secondary" onClick={() => setConfirmClearFallback(false)}>
                  取消
                </Button>
                <Button
                  appearance="primary"
                  onClick={() => {
                    setConfirmClearFallback(false);
                    postAction('clearFallbackCity');
                  }}
                >
                  清除
                </Button>
              </DialogActions>
            </DialogBody>
          </DialogSurface>
        </Dialog>
      </div>
    </FloatingScroll>
  );
};


export function CitySearch({ state, onSelect }: { state: UiState; onSelect: (index: number) => void }) {
  const [query, setQuery] = useState('');
  const [showSuggest, setShowSuggest] = useState(false);
  const anchorRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (state.cityResults.length > 0) {
      setShowSuggest(true);
    }
  }, [state.cityResults]);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (anchorRef.current && !anchorRef.current.contains(e.target as Node)) {
        setShowSuggest(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
  }, []);

  const triggerSearch = () => {
    const trimmed = query.trim();
    if (!trimmed) return;
    setShowSuggest(true);
    postAction('searchCity', { query: trimmed });
  };

  return (
            <div
              ref={anchorRef}
              style={{ display: 'flex', alignItems: 'center', gap: 8, width: '100%', minWidth: 0 }}
            >
              <div className="suggest-anchor">
                <Input
                  style={{ width: '100%' }}
                  placeholder="如：无锡、上海、北京、东京"
                  value={query}
                  contentAfter={state.netBusy ? <Spinner size="extra-tiny" /> : undefined}
                  onChange={(_, data) => setQuery(data.value)}
                  onFocus={() => {
                    if (state.cityResults.length > 0) setShowSuggest(true);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      triggerSearch();
                    }
                  }}
                />
                {showSuggest && state.cityResults.length > 0 && (
                  <div className="suggest-flyout" role="listbox">
                    {state.cityResults.map((c, idx) => (
                      <button
                        key={`${c.name}-${idx}`}
                        className="suggest-row"
                        onClick={() => {
                          setShowSuggest(false);
                          setQuery('');
                          onSelect(idx);
                        }}
                      >
                        <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                          {c.name}
                        </span>
                        <span className="f-caption tabular" style={{ flexShrink: 0, marginLeft: 8 }}>
                          {c.latitude.toFixed(2)}°, {c.longitude.toFixed(2)}°
                        </span>
                      </button>
                    ))}
                  </div>
                )}
              </div>
              <Button appearance="primary" disabled={state.netBusy || !query.trim()} onClick={triggerSearch}>
                搜索
              </Button>
            </div>
  );
}
