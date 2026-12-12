export type ThemeMode = 'light' | 'dark' | 'system';

export type FormalThemeId =
  | 'jantrar-blue'
  | 'indigo-corp'
  | 'emerald-corp'
  | 'graphite-corp'
  | 'rose-exec'
  | 'lavender-exec';

export type SpecialThemeId =
  | 'smart-olt'
  | 'cnb-automate'
  | 'multicables'
  | 'christmas'
  | 'dragon-ball'
  | 'ladybug'
  | 'win98'
  | 'gta-vi'
  | 'gears-eday';

export type AccentThemeId = FormalThemeId | SpecialThemeId;

export interface ThemeOptionMeta {
  id: AccentThemeId;
  label: string;
  shortLabel: string;
  badge: string;
  subtitle: string;
  swatchStyle: string;
  accentColor: string;
  modeLock: 'light' | 'dark' | null;
  tabTitle: string;
}

export interface LogoutThemeConfig {
  badge: string;
  title: string;
  subtitle: string;
  hint: string;
  confirmLabel: string;
  panelStyle: string;
  bannerStyle: string;
  subPanelStyle: string;
  confirmStyle: string;
  cancelStyle: string;
  mutedClass: string;
}

export const FORMAL_THEMES: ThemeOptionMeta[] = [
  {
    id: 'jantrar-blue',
    label: 'Azul Corporativo',
    shortLabel: 'Azul',
    badge: 'ESTÁNDAR',
    subtitle: 'Azul clásico JANTRAR',
    swatchStyle: 'background: #0080FF;',
    accentColor: '#0080FF',
    modeLock: null,
    tabTitle: 'Cablenet · Control de Programación OT',
  },
  {
    id: 'indigo-corp',
    label: 'Índigo Ejecutivo',
    shortLabel: 'Índigo',
    badge: 'ÍNDIGO',
    subtitle: 'Azul violeta ejecutivo',
    swatchStyle: 'background: #4F46E5;',
    accentColor: '#6366F1',
    modeLock: null,
    tabTitle: 'Cablenet · Control de Programación OT',
  },
  {
    id: 'emerald-corp',
    label: 'Esmeralda',
    shortLabel: 'Esmeralda',
    badge: 'ESMERALDA',
    subtitle: 'Verde petróleo sobrio',
    swatchStyle: 'background: #059669;',
    accentColor: '#10B981',
    modeLock: null,
    tabTitle: 'Cablenet · Control de Programación OT',
  },
  {
    id: 'graphite-corp',
    label: 'Grafito Neutro',
    shortLabel: 'Grafito',
    badge: 'GRAFITO',
    subtitle: 'Pizarra minimalista',
    swatchStyle: 'background: #475569;',
    accentColor: '#64748B',
    modeLock: null,
    tabTitle: 'Cablenet · Control de Programación OT',
  },
  {
    id: 'rose-exec',
    label: 'Rosa Empolvado',
    shortLabel: 'Rosa Corp',
    badge: 'ROSA CORP',
    subtitle: 'Rosa palo elegante y sobrio',
    swatchStyle: 'background: #BE4B72;',
    accentColor: '#BE4B72',
    modeLock: null,
    tabTitle: 'Cablenet · Control de Programación OT',
  },
  {
    id: 'lavender-exec',
    label: 'Lavanda Ciruela',
    shortLabel: 'Lavanda',
    badge: 'LAVANDA',
    subtitle: 'Ciruela suave sofisticado',
    swatchStyle: 'background: #7C52A6;',
    accentColor: '#7C52A6',
    modeLock: null,
    tabTitle: 'Cablenet · Control de Programación OT',
  },
];

export const SPECIAL_THEMES: ThemeOptionMeta[] = [
  {
    id: 'smart-olt',
    label: 'SmartOLT',
    shortLabel: 'SmartOLT',
    badge: 'SMARTOLT',
    subtitle: 'Inter · Navy Óptico (Oscuro) y Flatly (#0064C8 / #1fb325)',
    swatchStyle: 'background: linear-gradient(135deg, #06162f 40%, #0064C8 40% 72%, #1fb325 72%);',
    accentColor: '#0064C8',
    modeLock: null,
    tabTitle: 'SmartOLT · Control Operativo',
  },
  {
    id: 'cnb-automate',
    label: 'CNB Automate',
    shortLabel: 'CNB',
    badge: 'CNB',
    subtitle: 'CablenetTools · Slate y Coral (#ef562f)',
    swatchStyle: 'background: linear-gradient(135deg, #1e2939 48%, #ef562f 52%);',
    accentColor: '#ef562f',
    modeLock: null,
    tabTitle: 'CablenetTools',
  },
  {
    id: 'multicables',
    label: 'MultiCables',
    shortLabel: 'MultiCables',
    badge: 'MULTICABLES',
    subtitle: 'by cablenet · Azul Real, Cian y Carmesí',
    swatchStyle: 'background: linear-gradient(135deg, #1C457E 34%, #29A9E1 64%, #E91F27 100%);',
    accentColor: '#E91F27',
    modeLock: null,
    tabTitle: 'MultiCables · Control Operativo',
  },
  {
    id: 'christmas',
    label: 'Navidad (Rojo y Nieve)',
    shortLabel: 'Navidad',
    badge: 'NAVIDAD',
    subtitle: 'Rojo Santa con blanco nieve o noche invernal',
    swatchStyle:
      'background: linear-gradient(135deg, #C81E2B 50%, #FFFFFF 50%); box-shadow: inset 0 0 0 1px rgba(0,0,0,0.12);',
    accentColor: '#C81E2B',
    modeLock: null,
    tabTitle: 'Cablenet ❄ Navidad',
  },
  {
    id: 'dragon-ball',
    label: 'Dragon Ball',
    shortLabel: 'Dragon Ball',
    badge: 'KAME · DB',
    subtitle: 'Gi Naranja Kame, Azul y Esferas',
    swatchStyle: 'background: linear-gradient(135deg, #EA580C 50%, #1E3A8A 50%);',
    accentColor: '#EA580C',
    modeLock: null,
    tabTitle: 'Cablenet · Dragon Ball',
  },
  {
    id: 'ladybug',
    label: 'Miraculous Ladybug',
    shortLabel: 'Ladybug',
    badge: 'PARÍS',
    subtitle: 'Escarlata, lunares y negro Cat Noir',
    swatchStyle:
      'background: radial-gradient(circle at 30% 35%, #18181B 18%, transparent 19%), radial-gradient(circle at 70% 65%, #18181B 18%, transparent 19%), #DC2626;',
    accentColor: '#DC2626',
    modeLock: null,
    tabTitle: 'Cablenet · Miraculous Ladybug',
  },
  {
    id: 'win98',
    label: 'Windows 98 (Clásico)',
    shortLabel: 'Win 98',
    badge: 'WIN98',
    subtitle: 'Bisel 3D gris · Barra azul clásico',
    swatchStyle:
      'background: linear-gradient(135deg, #000080 50%, #c0c0c0 50%); box-shadow: inset 1px 1px 0 #ffffff;',
    accentColor: '#000080',
    modeLock: 'light',
    tabTitle: 'Cablenet · Control de Programación OT',
  },
  {
    id: 'gta-vi',
    label: 'Grand Theft Auto VI',
    shortLabel: 'GTA VI',
    badge: 'VICE CITY',
    subtitle: 'Vice City Dusk · Neón Rosa y Atardecer',
    swatchStyle:
      'background: linear-gradient(180deg, #4C5FCA 0%, #813DBB 30%, #CC46A0 58%, #FF885F 84%, #FFA948 100%);',
    accentColor: '#F76685',
    modeLock: 'dark',
    tabTitle: 'VICE CITY VI · Control Operativo',
  },
  {
    id: 'gears-eday',
    label: 'Gears of War: E-Day',
    shortLabel: 'E-Day',
    badge: 'E-DAY',
    subtitle: 'Grietas carmesí, obsidiana y acero',
    swatchStyle:
      'background: radial-gradient(circle at 50% 50%, #FF1E1E 0%, #990B0F 50%, #110A0B 88%); border-color: #FF2424;',
    accentColor: '#FF2424',
    modeLock: 'dark',
    tabTitle: 'E-DAY · Emergence Begins',
  },
];

export const CHRISTMAS_SNOWFLAKES = [
  { left: '6%', size: 11, delay: '0s', duration: '12s', opacity: 0.45 },
  { left: '18%', size: 9, delay: '-4s', duration: '15s', opacity: 0.35 },
  { left: '31%', size: 12, delay: '-2s', duration: '13s', opacity: 0.42 },
  { left: '45%', size: 9, delay: '-7s', duration: '16s', opacity: 0.34 },
  { left: '58%', size: 12, delay: '-1.5s', duration: '11.5s', opacity: 0.45 },
  { left: '71%', size: 10, delay: '-5.5s', duration: '14s', opacity: 0.38 },
  { left: '83%', size: 11, delay: '-3s', duration: '12.5s', opacity: 0.42 },
  { left: '94%', size: 9, delay: '-8s', duration: '15.5s', opacity: 0.35 },
];

export const ALL_THEME_OPTIONS: ThemeOptionMeta[] = [...FORMAL_THEMES, ...SPECIAL_THEMES];

export function isValidAccentTheme(v: string | null | undefined): v is AccentThemeId {
  return Boolean(v && ALL_THEME_OPTIONS.some((t) => t.id === v));
}

export function suppressTransitionOnThemeSwitch(): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.classList.add('jantrar-theme-switching');
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      root.classList.remove('jantrar-theme-switching');
    });
  });
}

export function getLogoutThemeConfig(
  themeId: AccentThemeId,
  meta: ThemeOptionMeta,
  dark: boolean
): LogoutThemeConfig {
  const cancelBase = dark
    ? 'border: 1px solid rgba(148, 163, 184, 0.28); background-color: rgba(15, 23, 42, 0.55); color: #e2e8f0;'
    : 'border: 1px solid #cbd5e1; background-color: #ffffff; color: #334155;';

  switch (themeId) {
    case 'win98':
      return {
        badge: 'WINDOWS 98 · JANTRAR',
        title: 'Cerrar Sesión de JANTRAR',
        subtitle: '¿Seguro que deseas salir de tu sesión activa?',
        hint: 'Tu sesión de trabajo en Windows 98 se cerrará de forma segura y volverás al acceso.',
        confirmLabel: 'Sí, Cerrar Sesión',
        panelStyle: 'background-color: #d4d0c8; border: 2px solid #404040; color: #000000;',
        bannerStyle: 'background: linear-gradient(90deg, #000080 0%, #1084d0 100%); color: #ffffff;',
        subPanelStyle: 'background-color: #ffffff; border: 1px solid #808080; color: #000000;',
        confirmStyle: 'background-color: #000080; border: 1px solid #000000; color: #ffffff;',
        cancelStyle: 'background-color: #d4d0c8; border: 1px solid #404040; color: #000000;',
        mutedClass: 'text-slate-700',
      };
    case 'gears-eday':
      return {
        badge: 'E-DAY · RETIRADA TÁCTICA',
        title: '¿Finalizar Guardia Operativa?',
        subtitle: 'Confirmar cierre de sesión en el Puesto de Mando.',
        hint: 'Revocaremos tu token de acceso en el servidor; cualquier gestión ya guardada permanecerá intacta.',
        confirmLabel: 'Confirmar Retirada',
        panelStyle:
          'background-color: #140E10; border: 2px solid #DC141C; color: #F5F2F0; box-shadow: 0 24px 60px rgba(220, 20, 28, 0.32);',
        bannerStyle:
          'background: radial-gradient(circle at 78% 50%, rgba(255, 36, 36, 0.30) 0%, transparent 55%), linear-gradient(90deg, #0D0708 0%, #240B0F 100%); border-bottom: 2px solid #DC141C; color: #F5F2F0;',
        subPanelStyle: 'background-color: #1F1518; border: 1px solid #572A30; color: #F5F2F0;',
        confirmStyle:
          'background: linear-gradient(135deg, #990B0F 0%, #DC141C 62%, #FF2424 100%); border: 1px solid #FF4D4D; color: #ffffff;',
        cancelStyle: 'background-color: #1F1518; border: 1px solid #572A30; color: #FECACA;',
        mutedClass: 'text-stone-300',
      };
    case 'gta-vi':
      return {
        badge: 'VICE CITY · SESIÓN',
        title: '¿Salir del Centro Operativo?',
        subtitle: 'Vice City Dusk · Desconexión segura de tu sesión.',
        hint: 'Cerraremos tu token actual y conservaremos tu configuración lista para el próximo turno.',
        confirmLabel: 'Salir Ahora',
        panelStyle:
          'background-color: #16162C; border: 1px solid #464080; color: #FFF1DC; box-shadow: 0 24px 60px rgba(204, 70, 160, 0.34);',
        bannerStyle:
          'background: linear-gradient(90deg, #4C5FCA 0%, #813DBB 30%, #CC46A0 60%, #FF885F 86%, #FFA948 100%); color: #FFF1DC;',
        subPanelStyle: 'background-color: #211E3D; border: 1px solid #464080; color: #FFF1DC;',
        confirmStyle:
          'background: linear-gradient(135deg, #CC46A0 0%, #F76685 58%, #FF885F 100%); border: 1px solid rgba(255, 169, 72, 0.65); color: #ffffff;',
        cancelStyle: 'background-color: #211E3D; border: 1px solid #464080; color: #FFF1DC;',
        mutedClass: 'text-purple-200',
      };
    case 'christmas':
      return {
        badge: 'NAVIDAD · CIERRE SEGURO',
        title: '¿Cerrar Sesión Navideña?',
        subtitle: 'Confirma antes de desconectar tu cuenta de JANTRAR.',
        hint: 'Tu tema navideño y filtros de base quedarán guardados hasta tu próximo ingreso.',
        confirmLabel: 'Sí, Cerrar Sesión',
        panelStyle: dark
          ? 'background-color: #111A2E; border: 2px solid #DC2626; color: #F8FAFC;'
          : 'background-color: #FFFFFF; border: 2px solid #C81E2B; color: #0F172A;',
        bannerStyle:
          'background: linear-gradient(90deg, #991B1B 0%, #C81E2B 55%, #DC2626 100%); border-bottom: 2px solid rgba(255,255,255,0.35); color: #FFFFFF;',
        subPanelStyle: dark
          ? 'background-color: #18233C; border: 1px solid #2E4066; color: #F8FAFC;'
          : 'background-color: #F1F6FC; border: 1px solid #C2D6EA; color: #0F172A;',
        confirmStyle:
          'background: linear-gradient(135deg, #B91C1C 0%, #C81E2B 60%, #DC2626 100%); border: 1px solid #991B1B; color: #FFFFFF;',
        cancelStyle: cancelBase,
        mutedClass: dark ? 'text-slate-300' : 'text-slate-600',
      };
    case 'dragon-ball':
      return {
        badge: 'KAME · DRAGON BALL',
        title: '¿Cerrar Sesión del Sistema?',
        subtitle: 'Confirma si deseas desconectar tu cuenta.',
        hint: 'Cerraremos la sesión activa limpiando el acceso local de forma segura.',
        confirmLabel: 'Sí, Cerrar Sesión',
        panelStyle: dark
          ? 'background-color: #111B33; border: 2px solid #F97316; color: #F8FAFC;'
          : 'background-color: #FFFFFF; border: 2px solid #EA580C; color: #0F172A;',
        bannerStyle:
          'background: linear-gradient(90deg, #172554 0%, #1E3A8A 62%, #1D4ED8 100%); border-bottom: 2px solid #F97316; color: #FFFFFF;',
        subPanelStyle: dark
          ? 'background-color: #182547; border: 1px solid #31477D; color: #F8FAFC;'
          : 'background-color: #FFF7ED; border: 1px solid #FDBA74; color: #0F172A;',
        confirmStyle:
          'background: linear-gradient(135deg, #C2410C 0%, #EA580C 60%, #F97316 100%); border: 1px solid #C2410C; color: #FFFFFF;',
        cancelStyle: cancelBase,
        mutedClass: dark ? 'text-slate-300' : 'text-slate-600',
      };
    case 'ladybug':
      return {
        badge: 'MIRACULOUS · PARÍS',
        title: '¿Cerrar Sesión Activa?',
        subtitle: 'Confirma si deseas salir del centro de control.',
        hint: 'Se invalidará tu sesión actual para proteger el acceso en este equipo.',
        confirmLabel: 'Sí, Cerrar Sesión',
        panelStyle: dark
          ? 'background-color: #13131C; border: 2px solid #E11D48; color: #FAFAFA;'
          : 'background-color: #FFFFFF; border: 2px solid #18181B; color: #18181B;',
        bannerStyle:
          'background: radial-gradient(rgba(24, 24, 27, 0.28) 2.5px, transparent 2.5px), radial-gradient(rgba(24, 24, 27, 0.22) 2.5px, transparent 2.5px), linear-gradient(90deg, #991B1B 0%, #DC2626 55%, #E11D48 100%); background-size: 24px 24px, 24px 24px, 100% 100%; background-position: 0 0, 12px 12px, 0 0; border-bottom: 2px solid #18181B; color: #FFFFFF;',
        subPanelStyle: dark
          ? 'background-color: #1D1D2B; border: 1px solid #3B3B52; color: #FAFAFA;'
          : 'background-color: #FDF2F4; border: 1px solid #E4B7C0; color: #18181B;',
        confirmStyle:
          'background: linear-gradient(135deg, #B91C1C 0%, #DC2626 60%, #E11D48 100%); border: 1px solid #18181B; color: #FFFFFF;',
        cancelStyle: cancelBase,
        mutedClass: dark ? 'text-zinc-300' : 'text-zinc-600',
      };
    case 'multicables':
      return {
        badge: 'MULTICABLES · CABLENET',
        title: '¿Cerrar Sesión Operativa?',
        subtitle: 'Confirma el cierre seguro de tu sesión.',
        hint: 'Tu sesión se cerrará en servidor y el navegador volverá al inicio de sesión.',
        confirmLabel: 'Sí, Cerrar Sesión',
        panelStyle: dark
          ? 'background-color: #101E38; border: 2px solid #29A9E1; color: #F8FAFC;'
          : 'background-color: #FFFFFF; border: 2px solid #1C457E; color: #0B1A30;',
        bannerStyle:
          'background: linear-gradient(90deg, #1C457E 0%, #216CA5 56%, #29A9E1 100%); border-bottom: 3px solid #E91F27; color: #FFFFFF;',
        subPanelStyle: dark
          ? 'background-color: #172B50; border: 1px solid #315591; color: #F8FAFC;'
          : 'background-color: #EFF6FC; border: 1px solid #B4CEE8; color: #0B1A30;',
        confirmStyle:
          'background: linear-gradient(135deg, #1C457E 0%, #216CA5 56%, #29A9E1 100%); border: 1px solid #1C457E; color: #FFFFFF;',
        cancelStyle: cancelBase,
        mutedClass: dark ? 'text-slate-300' : 'text-slate-600',
      };
    case 'cnb-automate':
      return {
        badge: 'CNB AUTOMATE · SESIÓN',
        title: '¿Cerrar Sesión en CablenetTools?',
        subtitle: 'Confirma que deseas desconectar tu cuenta.',
        hint: 'Se cerrará tu sesión operativa actual y regresarás al portal de acceso.',
        confirmLabel: 'Sí, Cerrar Sesión',
        panelStyle: dark
          ? 'background-color: #1e2939; border: 1px solid #4a5565; color: #ffffff;'
          : 'background-color: #ffffff; border: 1px solid #d1d5db; color: #101828;',
        bannerStyle:
          'background: linear-gradient(90deg, #1e2939 0%, #273447 100%); border-bottom: 2px solid #ef562f; color: #ffffff;',
        subPanelStyle: dark
          ? 'background-color: #273447; border: 1px solid #4a5565; color: #ffffff;'
          : 'background-color: #f3f4f6; border: 1px solid #d1d5db; color: #101828;',
        confirmStyle: 'background-color: #ef562f; border: 1px solid #eb4f27; color: #ffffff;',
        cancelStyle: cancelBase,
        mutedClass: dark ? 'text-gray-300' : 'text-gray-600',
      };
    case 'smart-olt':
      return {
        badge: 'SMARTOLT · SESIÓN',
        title: '¿Cerrar Sesión en SmartOLT?',
        subtitle: 'Confirma que deseas desconectar tu sesión actual.',
        hint: 'Se cerrará tu acceso operativo y regresarás al inicio de sesión.',
        confirmLabel: 'Cerrar sesión',
        panelStyle: dark
          ? 'background-color: rgba(15, 26, 46, 0.96); border: 1px solid rgba(255, 255, 255, 0.14); border-radius: 10px; box-shadow: 0 8px 28px rgba(0, 0, 0, 0.45); color: #e2e8f0; font-family: "Inter Variable", "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;'
          : 'background-color: #ffffff; border: 1px solid #dce4ec; border-radius: 6px; box-shadow: 0 4px 18px rgba(0, 0, 0, 0.14); color: #2c3e50; font-family: "Inter Variable", "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;',
        bannerStyle: dark
          ? 'background: linear-gradient(135deg, #06162f 0%, #071b3d 62%, #0064c8 100%); border-bottom: 1px solid rgba(255, 255, 255, 0.14); color: #ffffff;'
          : 'background: linear-gradient(90deg, #1b2f45 0%, #2c3e50 62%, #0064C8 100%); border-bottom: 2px solid #1fb325; color: #ffffff;',
        subPanelStyle: dark
          ? 'background-color: rgba(30, 48, 80, 0.47); border: 1px solid rgba(255, 255, 255, 0.1); border-radius: 8px; color: #e2e8f0;'
          : 'background-color: #f7f9fc; border: 1px solid #e3e8ef; border-radius: 8px; color: #2c3e50;',
        confirmStyle: dark
          ? 'background-color: #ef4444; border: 1px solid #dc2626; border-radius: 4px; color: #ffffff; box-shadow: 0 2px 5px rgba(0, 0, 0, 0.26);'
          : 'background-color: #e74c3c; border: 1px solid #c0392b; border-radius: 4px; color: #ffffff; box-shadow: 0 2px 5px rgba(0, 0, 0, 0.22);',
        cancelStyle: dark
          ? 'background-color: #5b6b82; border: 1px solid rgba(255, 255, 255, 0.12); border-radius: 4px; color: #ffffff;'
          : 'background-color: #95a5a6; border: 1px solid #7f8c8d; border-radius: 4px; color: #ffffff;',
        mutedClass: dark ? 'text-slate-300' : 'text-[#64748b]',
      };
    default:
      return {
        badge: `${meta.badge} · SESIÓN`,
        title: '¿Cerrar Sesión en JANTRAR?',
        subtitle: 'Confirma si deseas finalizar tu sesión actual.',
        hint: 'Se cerrará tu acceso de forma segura en este navegador y regresarás al inicio de sesión.',
        confirmLabel: 'Sí, Cerrar Sesión',
        panelStyle: dark
          ? 'background-color: #0c1324; border: 1px solid #334155; color: #f1f5f9;'
          : 'background-color: #ffffff; border: 1px solid #cbd5e1; color: #0f172a;',
        bannerStyle: `background-color: ${meta.accentColor}; color: #ffffff;`,
        subPanelStyle: dark
          ? 'background-color: #060a14; border: 1px solid #1e293b; color: #f1f5f9;'
          : 'background-color: #f8fafc; border: 1px solid #e2e8f0; color: #0f172a;',
        confirmStyle: 'background-color: #e11d48; border: 1px solid #be123c; color: #ffffff;',
        cancelStyle: cancelBase,
        mutedClass: dark ? 'text-slate-400' : 'text-slate-600',
      };
  }
}
