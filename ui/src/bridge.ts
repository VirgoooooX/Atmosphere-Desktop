import { UiState } from './types';

declare global {
  interface Window {
    chrome?: {
      webview?: {
        postMessage: (msg: unknown) => void;
        addEventListener: (type: 'message', listener: (ev: { data: unknown }) => void) => void;
        removeEventListener: (type: 'message', listener: (ev: { data: unknown }) => void) => void;
      };
    };
  }
}

export function isWebViewHost(): boolean {
  return Boolean(window.chrome?.webview?.postMessage);
}

export function postAction(type: string, payload: Record<string, unknown> = {}): void {
  if (window.chrome?.webview?.postMessage) {
    window.chrome.webview.postMessage({ type, ...payload });
  }
}

export function subscribeState(onState: (state: UiState) => void): () => void {
  const webview = window.chrome?.webview;
  if (!webview) {
    onState(DEV_MOCK_STATE);
    return () => {};
  }
  const handler = (ev: { data: unknown }) => {
    const raw = ev.data;
    const parsed = typeof raw === 'string' ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === 'object' && 'screens' in parsed) {
      onState(parsed as UiState);
    }
  };
  webview.addEventListener('message', handler);
  postAction('ready');
  return () => webview.removeEventListener('message', handler);
}

export function coverUrl(id: string, rev: number, systemVersion?: number): string {
  if (!isWebViewHost()) return '';
  if (id === '@system') return systemVersion ? 'https://preview.atmosphere.invalid/cover/system/' + systemVersion : '';
  const key = id;
  return `https://atmosphere.app/cover/${encodeURIComponent(key)}.webp?r=${rev}`;
}

export const DEV_MOCK_STATE: UiState = {
  version: '0.3.0',
  scenesDir: 'C:\\Program Files\\Atmosphere\\scenes',
  windowMaximized: false,
  activeMonitorIndex: 0,
  screens: [
    { id: 'DISPLAY1', name: '故宫角楼', packageId: 'forbidden-city-corner-tower', reason: '播放中', w: 3840, h: 2160 },
    { id: 'DISPLAY2', name: '灯塔海岸', packageId: 'lighthouse-coast', reason: '窗口遮挡', w: 2560, h: 1440 },
  ],
  paused: false,
  always: false,
  independent: false,
  scene: {
    mode: 0,
    pick: 0,
    season: 4,
    kind: 1,
    hour: 15.5,
    absolute_hour: false,
    weather_override: false,
    phase: null,
    date: null,
    day: 0,
    package: 'forbidden-city-corner-tower',
    frozen_water: false,
    custom_tint: true,
    custom_sky: false,
    glass_drops: 'auto',
    modified: false,
  },
  livePackage: 'forbidden-city-corner-tower',
  packageName: '故宫角楼',
  hasCandidate: false,
  loading: false,
  applying: false,
  library: [
    { id: '@system', name: '跟随系统壁纸', description: '自动跟随 Windows 换图', version: 0, latestVersion: 0, updateAvailable: false, customImage: false, size: 0, removable: false, installed: true, builtin: false, official: false, downloadDone: null, downloadTotal: null },
    {
      id: 'mountain',
      name: '山谷林海',
      description: '云海群山与松林',
      version: 5,
      latestVersion: 5,
      updateAvailable: false,
      customImage: false,
      size: 27788939,
      removable: false,
      installed: false,
      builtin: false,
      official: true,
      downloadDone: null,
      downloadTotal: null,
    },
    {
      id: 'lighthouse-coast',
      name: '灯塔海岸',
      description: '礁石灯塔与海浪',
      version: 4,
      latestVersion: 4,
      updateAvailable: false,
      customImage: false,
      size: 38271696,
      removable: true,
      installed: true,
      builtin: false,
      official: true,
      downloadDone: null,
      downloadTotal: null,
    },
    {
      id: 'alpine-meadow',
      name: '雪山草甸',
      description: '雪山湖泊与草甸',
      version: 4,
      latestVersion: 4,
      updateAvailable: false,
      customImage: false,
      size: 48553811,
      removable: false,
      installed: false,
      builtin: false,
      official: true,
      downloadDone: null,
      downloadTotal: null,
    },
    {
      id: 'forbidden-city-corner-tower',
      name: '故宫角楼',
      description: '紫禁城角楼与护城河',
      version: 5,
      latestVersion: 5,
      updateAvailable: false,
      customImage: false,
      size: 45408227,
      removable: true,
      installed: true,
      builtin: false,
      official: true,
      downloadDone: null,
      downloadTotal: null,
    },
  ],
  catalogBusy: false,
  city: {
    name: '北京市 · 东城区（故宫）',
    latitude: 39.921,
    longitude: 116.386,
    timezone: 'Asia/Shanghai',
  },
  forecast: { temp: -2, kind: 0, ageMinutes: 3 },
  weatherManual: false,
  declaredLocation: true,
  fallbackCity: true,
  supportsFrozen: true,
  frozenWater: false,
  isCustomImage: false,
  weatherTag: '实时预报',
  netStatus: '',
  netBusy: false,
  cityResults: [],
  fps: 60,
  scale: 100,
  battery: false,
  batteryFull: false,
  iconWeather: true,
  taskbarWeather: true,
  syncAccent: true,
  autorun: true,
  disableUpdateCheck: false,
  updater: {
    status: '已是最新版本',
    detail: '',
    button: '检查更新',
    busy: false,
    hasUpdate: false,
  },
  favorites: [],
  toastSeq: 0,
  toastMessage: '',
  coverRev: 1,
  resumeSeq: 0,
};
