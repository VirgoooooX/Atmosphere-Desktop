export type GlassDropsMode = 'fullscreen' | 'mask' | 'off';
export type GlassDropsOverride = 'auto' | 'mask' | 'fullscreen' | 'off';

export interface SceneEffects {
  glassDrops: GlassDropsMode;
  petals: boolean;
  leaves: boolean;
  fireflies: boolean;
  dust: boolean;
  fog: boolean;
  cloudShadows: boolean;
  lightning: boolean;
}

export const DEFAULT_SCENE_EFFECTS: SceneEffects = {
  glassDrops: 'fullscreen',
  petals: true,
  leaves: true,
  fireflies: true,
  dust: true,
  fog: true,
  cloudShadows: true,
  lightning: true,
};

export interface SceneState {
  mode: number;
  pick: number;
  season: number;
  kind: number;
  hour: number | null;
  absolute_hour: boolean;
  weather_override: boolean;
  phase: number | null;
  date: string | null;
  day: number;
  package: string;
  frozen_water: boolean;
  custom_tint: boolean;
  custom_sky: boolean;
  glass_drops?: GlassDropsOverride;
  modified?: boolean;
}

export interface ScreenState {
  systemVersion?: number;
  systemError?: boolean;
  fallback?: boolean;
  id: string;
  name: string;
  packageId: string;
  reason: string;
  w: number;
  h: number;
}

export interface LibraryEntry {
  id: string;
  name: string;
  description: string;
  version: number;
  latestVersion: number;
  updateAvailable: boolean;
  customImage: boolean;
  editable?: boolean;
  size: number;
  removable: boolean;
  installed: boolean;
  builtin: boolean;
  official: boolean;
  downloadDone: number | null;
  downloadTotal: number | null;
}

export interface CityInfo {
  name: string;
  latitude: number;
  longitude: number;
  timezone: string;
}

export interface ForecastInfo {
  temp: number;
  kind: number;
  ageMinutes: number;
}

export interface UpdaterInfo {
  status: string;
  detail: string;
  button: string;
  busy: boolean;
  hasUpdate: boolean;
}

export interface UiState {
  onboarding?: boolean;
  settingsError?: boolean;
  mountainPending?: boolean;
  recoveryError?: string;
  fallbackLocation?: CityInfo | null;
  version: string;
  scenesDir: string;
  windowMaximized: boolean;
  activeMonitorIndex: number;
  screens: ScreenState[];
  paused: boolean;
  always: boolean;
  independent: boolean;
  scene: SceneState;
  livePackage: string;
  packageName: string;
  hasCandidate: boolean;
  loading: boolean;
  applying: boolean;
  library: LibraryEntry[];
  catalogBusy: boolean;
  city: CityInfo | null;
  forecast: ForecastInfo | null;
  weatherManual: boolean;
  declaredLocation: boolean;
  fallbackCity: boolean;
  supportsFrozen: boolean;
  frozenWater: boolean;
  isCustomImage: boolean;
  customSkyAvailable?: boolean;
  sceneEffects?: SceneEffects;
  sceneHasWeatherMask?: boolean;
  sceneHasGlassMask?: boolean;
  workshop?: {
    name: string;
    size: number;
    slots: number[];
    discrete: boolean;
    schedule: number[];
    replacing: boolean;
    revision: number;
    fallbacks: {
      requested: number;
      base: number;
      overcast: number | null;
      mist: number | null;
      night: number | null;
    }[];
    fallbackDescription: string;
    applyTrial: boolean;
    effects?: SceneEffects;
  } | null;
  weatherTag: string;
  netStatus: string;
  netBusy: boolean;
  cityResults: CityInfo[];
  fps: number;
  scale: number;
  battery: boolean;
  batteryFull: boolean;
  iconWeather: boolean;
  taskbarWeather: boolean;
  syncAccent: boolean;
  autorun: boolean;
  disableUpdateCheck: boolean;
  updater: UpdaterInfo;
  favorites: SceneState[];
  toastSeq: number;
  toastMessage: string;
  coverRev: number;
  resumeSeq?: number;
}

export type MainTab = 'wallpaper' | 'workshop' | 'weather' | 'settings';
export type WorkspaceTab = 'library' | 'atmosphere' | 'details';

export const MODES = ['实时同步', '四季流转', '固定场景', '完全随机'] as const;

export const WEATHER_NAMES = [
  '自动',
  '晴朗',
  '少云',
  '多云',
  '阴天',
  '浓雾',
  '小雨',
  '中雨',
  '大雨',
  '雷雨',
  '小雪',
  '中雪',
  '大雪',
  '暴雪',
  '雨夹雪',
] as const;

export const SEASONS = [
  { id: 0, name: '自动' },
  { id: 2, name: '春季' },
  { id: 1, name: '夏季' },
  { id: 3, name: '秋季' },
  { id: 4, name: '冬季' },
] as const;

export const PRESET_GROUPS = [
  {
    season: 2,
    label: '春季',
    items: [
      { index: 0, name: '春日晨露' },
      { index: 1, name: '春日暖阳' },
      { index: 2, name: '春雨绵绵' },
      { index: 3, name: '春风花落' },
      { index: 4, name: '春夜月色' },
    ],
  },
  {
    season: 1,
    label: '夏季',
    items: [
      { index: 5, name: '盛夏晴空' },
      { index: 6, name: '夏日多云' },
      { index: 7, name: '盛夏雷雨' },
      { index: 8, name: '雨后彩虹' },
      { index: 9, name: '夏夜流萤' },
    ],
  },
  {
    season: 3,
    label: '秋季',
    items: [
      { index: 10, name: '深秋薄霜' },
      { index: 11, name: '金秋夕照' },
      { index: 12, name: '秋雨萧瑟' },
      { index: 13, name: '秋风落叶' },
      { index: 14, name: '中秋满月' },
    ],
  },
  {
    season: 4,
    label: '冬季',
    items: [
      { index: 15, name: '冬晨日出' },
      { index: 16, name: '冬日飘雪' },
      { index: 17, name: '冬日寒雾' },
      { index: 18, name: '晨光融霜' },
      { index: 19, name: '冬夜静谧' },
    ],
  },
] as const;

export const MOON_PHASES = [
  { value: null, label: '自动' },
  { value: 0.0, label: '新月' },
  { value: 0.125, label: '娥眉月' },
  { value: 0.25, label: '上弦月' },
  { value: 0.375, label: '盈凸月' },
  { value: 0.5, label: '满月' },
  { value: 0.625, label: '亏凸月' },
  { value: 0.75, label: '下弦月' },
  { value: 0.875, label: '残月' },
] as const;

export function sameSceneId(a: string, b: string): boolean {
  const norm = (s: string) => {
    const t = s.trim().toLowerCase();
    return t;
  };
  return norm(a) === norm(b);
}

export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return '';
  const mb = bytes / (1024 * 1024);
  return mb >= 10 ? `${mb.toFixed(1)} MB` : `${mb.toFixed(2)} MB`;
}

export function formatHour(hour: number | null): string {
  if (hour === null || Number.isNaN(hour)) return '自动';
  const clamped = ((hour % 24) + 24) % 24;
  const hh = Math.floor(clamped);
  const mm = Math.round((clamped - hh) * 60) % 60;
  return `${String(hh).padStart(2, '0')}:${String(mm).padStart(2, '0')}`;
}

export function seasonTitle(season: number, frozen: boolean, supportsFrozen: boolean): string {
  if (season === 4 && frozen && supportsFrozen) return '冬季 · 冻河';
  return SEASONS.find((s) => s.id === season)?.name ?? '自动';
}

export function weatherTitle(scene: SceneState, forecast: ForecastInfo | null, tag: string): string {
  if (scene.kind > 0 && scene.kind < WEATHER_NAMES.length) {
    return WEATHER_NAMES[scene.kind];
  }
  if (scene.mode === 1 || scene.mode === 3) return '随机天气';
  if (scene.mode === 2) return WEATHER_NAMES[1];
  if (forecast && forecast.kind >= 0 && forecast.kind + 1 < WEATHER_NAMES.length) {
    return WEATHER_NAMES[forecast.kind + 1];
  }
  return tag || '自动';
}

export function sceneEqual(a: SceneState, b: SceneState): boolean {
  const sameHour =
    (a.hour === null && b.hour === null) ||
    (a.hour !== null && b.hour !== null && Math.abs(a.hour - b.hour) < 0.01);
  const samePhase =
    (a.phase === null && b.phase === null) ||
    (a.phase !== null && b.phase !== null && Math.abs(a.phase - b.phase) < 0.01);
  return (
    sameSceneId(a.package, b.package) &&
    a.mode === b.mode &&
    a.pick === b.pick &&
    a.season === b.season &&
    a.kind === b.kind &&
    sameHour &&
    a.absolute_hour === b.absolute_hour &&
    a.weather_override === b.weather_override &&
    samePhase &&
    (a.date ?? '') === (b.date ?? '') &&
    a.day === b.day &&
    a.frozen_water === b.frozen_water &&
    a.custom_tint === b.custom_tint &&
    a.custom_sky === b.custom_sky &&
    (a.glass_drops ?? 'auto') === (b.glass_drops ?? 'auto')
  );
}
