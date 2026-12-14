<script lang="ts">
  import { sanitizeHexColor } from './filterUtils';
  import { formatEtaSeconds as formatEta } from './dateFormat';
  export interface TransferProgressState {
    active: boolean;
    processed: number;
    total: number;
    percent: number;
    currentBatch: number;
    totalBatches: number;
    elapsedSeconds: number;
    estimatedRemainingSeconds: number | null;
    ratePerSecond: number;
    actionLabel: string;
  }

  interface Props {
    progress: TransferProgressState;
    themeId: string;
    accentColor: string;
    isDarkMode?: boolean;
    forceDarkSurface?: boolean;
  }

  let {
    progress,
    themeId,
    accentColor,
    isDarkMode = true,
    forceDarkSurface = false,
  }: Props = $props();

  const useDark = $derived(
    themeId === 'gta-vi' || themeId === 'gears-eday'
      ? true
      : themeId === 'win98'
        ? false
        : forceDarkSurface || isDarkMode
  );

  const clampedPct = $derived(Math.min(100, Math.max(0, Math.round(progress.percent))));
  const riderLeftCss = $derived(`clamp(14px, ${clampedPct}%, calc(100% - 14px))`);

  const themeVisual = $derived.by(() => {
    switch (themeId) {
      case 'dragon-ball':
        return {
          badge: 'KAME · NUBE VOLADORA',
          containerStyle: useDark
            ? 'background: linear-gradient(135deg, #0f1b38 0%, #172554 100%); border: 1.5px solid #f97316; color: #f8fafc;'
            : 'background: linear-gradient(135deg, #fff7ed 0%, #ffedd5 100%); border: 1.5px solid #ea580c; color: #0f172a;',
          trackStyle: useDark
            ? 'background: linear-gradient(90deg, rgba(15, 23, 42, 0.92), rgba(30, 58, 138, 0.72)); border: 1px solid rgba(251, 146, 60, 0.45);'
            : 'background: #dbeafe; border: 1px solid #fdba74;',
          fillStyle: 'background: linear-gradient(90deg, #c2410c 0%, #ea580c 42%, #f59e0b 78%, #fde047 100%); box-shadow: 0 0 14px rgba(249, 115, 22, 0.55);',
          badgeStyle: 'background: rgba(249, 115, 22, 0.2); border: 1px solid rgba(251, 146, 60, 0.55); color: ' + (useDark ? '#fed7aa' : '#9a3412') + ';',
          accentTextClass: useDark ? 'text-amber-300' : 'text-orange-700',
        };
      case 'christmas':
        return {
          badge: 'NAVIDAD · ENVÍO EN CURSO',
          containerStyle: useDark
            ? 'background: linear-gradient(135deg, #111a2e 0%, #1f1728 100%); border: 1.5px solid #dc2626; color: #f8fafc;'
            : 'background: linear-gradient(135deg, #ffffff 0%, #fef2f2 100%); border: 1.5px solid #c81e2b; color: #0f172a;',
          trackStyle: useDark
            ? 'background: #0b1324; border: 1px solid rgba(248, 113, 113, 0.4);'
            : 'background: #fee2e2; border: 1px solid #fca5a5;',
          fillStyle: 'background: repeating-linear-gradient(135deg, #dc2626 0px, #dc2626 10px, #ef4444 10px, #ef4444 14px, #16a34a 14px, #16a34a 22px); box-shadow: 0 0 12px rgba(220, 38, 38, 0.45);',
          badgeStyle: 'background: rgba(220, 38, 38, 0.18); border: 1px solid rgba(248, 113, 113, 0.5); color: ' + (useDark ? '#fecaca' : '#991b1b') + ';',
          accentTextClass: useDark ? 'text-rose-300' : 'text-rose-700',
        };
      case 'ladybug':
        return {
          badge: 'MIRACULOUS · TRASLADO',
          containerStyle: useDark
            ? 'background: linear-gradient(135deg, #16121d 0%, #26101b 100%); border: 1.5px solid #e11d48; color: #fafafa;'
            : 'background: linear-gradient(135deg, #fff1f2 0%, #ffe4e6 100%); border: 1.5px solid #18181b; color: #18181b;',
          trackStyle: useDark
            ? 'background-color: #121017; background-image: radial-gradient(rgba(255,255,255,0.12) 1.5px, transparent 1.5px); background-size: 14px 14px; border: 1px solid rgba(225, 29, 72, 0.45);'
            : 'background-color: #fecdd3; border: 1px solid #18181b;',
          fillStyle: 'background-color: #dc2626; background-image: radial-gradient(rgba(24, 24, 27, 0.58) 2.2px, transparent 2.4px), radial-gradient(rgba(24, 24, 27, 0.48) 2px, transparent 2.2px); background-size: 16px 16px; background-position: 0 0, 8px 8px; box-shadow: 0 0 12px rgba(220, 38, 38, 0.48);',
          badgeStyle: 'background: rgba(220, 38, 38, 0.2); border: 1px solid rgba(244, 63, 94, 0.5); color: ' + (useDark ? '#fecdd3' : '#881337') + ';',
          accentTextClass: useDark ? 'text-rose-300' : 'text-rose-700',
        };
      case 'win98':
        return {
          badge: 'Copiando...',
          containerStyle: 'background-color: #d4d0c8; border: 2px solid; border-color: #dfdfdf #404040 #404040 #dfdfdf; box-shadow: inset 1px 1px 0 #ffffff, inset -1px -1px 0 #808080, 2px 2px 0 #000000; color: #000000; border-radius: 0px; font-family: Tahoma, "MS Sans Serif", Arial, sans-serif;',
          trackStyle: 'background-color: #d4d0c8; border-top: 1px solid #808080; border-left: 1px solid #808080; border-right: 1px solid #ffffff; border-bottom: 1px solid #ffffff; box-shadow: inset 1px 1px 0 #404040; padding: 2px; height: 18px; border-radius: 0px;',
          fillStyle: 'background-color: transparent; background-image: repeating-linear-gradient(90deg, #000080 0px, #000080 8px, #d4d0c8 8px, #d4d0c8 10px); border-radius: 0px;',
          badgeStyle: 'background: linear-gradient(90deg, #000080 0%, #1084d0 100%); color: #ffffff; border-radius: 0px;',
          accentTextClass: 'text-[#000080]',
        };
      case 'gta-vi':
        return {
          badge: 'VICE CITY · EN RUTA',
          containerStyle: 'background: linear-gradient(135deg, #16162c 0%, #241b44 100%); border: 1.5px solid #cc46a0; color: #fff1dc;',
          trackStyle: 'background: #100f22; border: 1px solid rgba(247, 102, 133, 0.45);',
          fillStyle: 'background: linear-gradient(90deg, #4c5fca 0%, #813dbb 34%, #cc46a0 66%, #ff885f 86%, #ffa948 100%); box-shadow: 0 0 14px rgba(247, 102, 133, 0.5);',
          badgeStyle: 'background: rgba(204, 70, 160, 0.25); border: 1px solid rgba(255, 169, 72, 0.55); color: #ffe4c4;',
          accentTextClass: 'text-amber-300',
        };
      case 'gears-eday':
        return {
          badge: 'E-DAY · DESPLIEGUE',
          containerStyle: 'background: linear-gradient(135deg, #140b0c 0%, #220d11 100%); border: 1.5px solid #dc141c; color: #f5f2f0;',
          trackStyle: 'background: #0c0607; border: 1px solid rgba(220, 20, 28, 0.5);',
          fillStyle: 'background: linear-gradient(90deg, #450a0a 0%, #990b0f 45%, #dc141c 80%, #ff2424 100%); box-shadow: 0 0 14px rgba(255, 36, 36, 0.55);',
          badgeStyle: 'background: rgba(220, 20, 28, 0.22); border: 1px solid rgba(255, 77, 77, 0.5); color: #fecaca;',
          accentTextClass: 'text-red-400',
        };
      case 'multicables':
        return {
          badge: 'MULTICABLES · TRASLADO',
          containerStyle: useDark
            ? 'background: linear-gradient(135deg, #0d1b35 0%, #152b54 100%); border: 1.5px solid #29a9e1; color: #f8fafc;'
            : 'background: linear-gradient(135deg, #eff6fc 0%, #e0f2fe 100%); border: 1.5px solid #1c457e; color: #0b1a30;',
          trackStyle: useDark
            ? 'background: #081226; border: 1px solid rgba(41, 169, 225, 0.45);'
            : 'background: #dbeafe; border: 1px solid #93c5fd;',
          fillStyle: 'background: linear-gradient(90deg, #1c457e 0%, #216ca5 48%, #29a9e1 82%, #e91f27 100%); box-shadow: 0 0 12px rgba(41, 169, 225, 0.45);',
          badgeStyle: 'background: rgba(41, 169, 225, 0.2); border: 1px solid rgba(41, 169, 225, 0.5); color: ' + (useDark ? '#bae6fd' : '#1c457e') + ';',
          accentTextClass: useDark ? 'text-sky-300' : 'text-[#1c457e]',
        };
      case 'cnb-automate':
        return {
          badge: 'CNB AUTOMATE · LOTE',
          containerStyle: useDark
            ? 'background: #1e2939; border: 1.5px solid #ef562f; color: #ffffff;'
            : 'background: #f9fafb; border: 1.5px solid #ef562f; color: #101828;',
          trackStyle: useDark
            ? 'background: #111827; border: 1px solid rgba(239, 86, 47, 0.45);'
            : 'background: #e5e7eb; border: 1px solid #fdba74;',
          fillStyle: 'background: linear-gradient(90deg, #c2410c 0%, #ef562f 60%, #fb923c 100%); box-shadow: 0 0 12px rgba(239, 86, 47, 0.45);',
          badgeStyle: 'background: rgba(239, 86, 47, 0.2); border: 1px solid rgba(239, 86, 47, 0.55); color: ' + (useDark ? '#fed7aa' : '#9a3412') + ';',
          accentTextClass: useDark ? 'text-orange-300' : 'text-orange-700',
        };
      case 'smart-olt':
        return {
          badge: 'SMARTOLT · PROCESO',
          containerStyle: useDark
            ? 'background: rgba(15, 26, 46, 0.94); border: 1px solid rgba(255, 255, 255, 0.14); box-shadow: 0 4px 18px rgba(0, 0, 0, 0.28); border-radius: 10px; color: #e2e8f0; font-family: "Inter Variable", "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;'
            : 'background: #ffffff; border: 1px solid #dce4ec; box-shadow: 0 2px 6px rgba(0, 0, 0, 0.08); border-radius: 4px; color: #2c3e50; font-family: "Inter Variable", "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;',
          trackStyle: useDark
            ? 'background: rgba(255, 255, 255, 0.08); border: 1px solid rgba(255, 255, 255, 0.12); border-radius: 4px;'
            : 'background: #ecf0f1; border: 1px solid #dce4ec; border-radius: 4px;',
          fillStyle: useDark
            ? 'background: linear-gradient(90deg, #0064c8 0%, #3498db 55%, #45b942 100%); box-shadow: 0 0 10px rgba(69, 185, 66, 0.45); border-radius: 3px;'
            : 'background: linear-gradient(90deg, #0064C8 0%, #3498db 55%, #1fb325 100%); border-radius: 3px;',
          badgeStyle: useDark
            ? 'background: rgba(0, 100, 200, 0.24); border: 1px solid rgba(140, 200, 255, 0.35); color: #8cc8ff; border-radius: 3px;'
            : 'background: #0064C8; border: 1px solid #0052a3; color: #ffffff; border-radius: 3px;',
          accentTextClass: useDark ? 'text-[#8cc8ff]' : 'text-[#217dbb]',
        };
      default:
        return {
          badge: 'TRASLADO FUERA DE ÁREA',
          containerStyle: useDark
            ? 'background: #0b1326; border: 1px solid rgba(56, 189, 248, 0.35); color: #f8fafc;'
            : 'background: #f8fafc; border: 1px solid #cbd5e1; color: #0f172a;',
          trackStyle: useDark
            ? 'background: #1e293b; border: 1px solid rgba(148, 163, 184, 0.25);'
            : 'background: #e2e8f0; border: 1px solid #cbd5e1;',
          fillStyle: `background: linear-gradient(90deg, ${accentColor || '#0080FF'} 0%, #10b981 100%);`,
          badgeStyle: `background: ${accentColor || '#0080FF'}22; border: 1px solid ${accentColor || '#0080FF'}66; color: ${useDark ? '#e0f2fe' : '#0f172a'};`,
          accentTextClass: useDark ? 'text-sky-300' : 'text-sky-700',
        };
    }
  });
</script>

{#if themeId === 'win98'}
  <!-- DIÁLOGO CLÁSICO DE PROGRESO WINDOWS 98 -->
  <div
    data-transfer-progress="true"
    data-theme-visual="win98"
    class="p-0.5 transition-colors select-none"
    style={themeVisual.containerStyle}
  >
    <!-- Barra de título clásica de ventana Win98 -->
    <div
      class="px-2 py-1 flex items-center justify-between gap-2 text-[11px] font-bold text-white"
      style={themeVisual.badgeStyle}
    >
      <div class="flex items-center gap-1.5 min-w-0">
        <svg class="w-3.5 h-3.5 flex-shrink-0" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M1 3H6L7.5 5H15V13H1V3Z" fill="#FACC15" stroke="#000000" stroke-width="1"/>
          <path d="M1 5.5H15" stroke="#854D0E" stroke-width="1"/>
        </svg>
        <span class="truncate">{themeVisual.badge} ({clampedPct}%)</span>
      </div>
      <div class="flex items-center gap-0.5 flex-shrink-0" aria-hidden="true">
        <span class="w-3.5 h-3.5 bg-[#d4d0c8] text-black text-[9px] leading-none font-bold flex items-center justify-center border border-[#404040] shadow-[inset_1px_1px_0_#fff,inset_-1px_-1px_0_#808080]">?</span>
        <span class="w-3.5 h-3.5 bg-[#d4d0c8] text-black text-[9px] leading-none font-bold flex items-center justify-center border border-[#404040] shadow-[inset_1px_1px_0_#fff,inset_-1px_-1px_0_#808080]">×</span>
      </div>
    </div>

    <div class="p-2.5 space-y-2 text-[11px] text-black">
      <!-- Fila clásica carpeta a carpeta + resumen -->
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <div class="flex items-center gap-1 flex-shrink-0" aria-label="Windows 98">
            <svg class="w-4 h-3.5" viewBox="0 0 20 16" fill="none">
              <path d="M1 3H7L9 5H19V14H1V3Z" fill="#FACC15" stroke="#000000" stroke-width="1"/>
            </svg>
            <span class="text-[10px] font-bold text-[#000080]">&#8594;</span>
            <svg class="w-3 h-3.5 jantrar-float" viewBox="0 0 14 16" fill="none">
              <rect x="2" y="1" width="10" height="14" fill="#FFFFFF" stroke="#000000" stroke-width="1"/>
              <path d="M4 5H10M4 8H10M4 11H8" stroke="#000080" stroke-width="1"/>
            </svg>
            <span class="text-[10px] font-bold text-[#000080]">&#8594;</span>
            <svg class="w-4 h-3.5" viewBox="0 0 20 16" fill="none">
              <path d="M1 3H7L9 5H19V14H1V3Z" fill="#FACC15" stroke="#000000" stroke-width="1"/>
            </svg>
          </div>
          <span class="font-bold truncate">
            {progress.actionLabel}: {progress.processed} de {progress.total}
          </span>
        </div>

        <div class="flex flex-wrap items-center gap-2 text-[11px] tabular-nums">
          <span>Lote {progress.currentBatch}/{progress.totalBatches}</span>
          {#if progress.ratePerSecond > 0}
            <span>· {progress.ratePerSecond} OTs/s</span>
          {/if}
          <span>· Restante: {formatEta(progress.estimatedRemainingSeconds)}</span>
        </div>
      </div>

      <!-- Barra de progreso clásica Windows 98 por bloques azules -->
      <div class="w-full overflow-hidden relative" style={themeVisual.trackStyle}>
        <div
          class="h-full transition-all duration-300 ease-out"
          style={`width: ${Math.max(4, clampedPct)}%; ${themeVisual.fillStyle}`}
        ></div>
      </div>
    </div>
  </div>
{:else}
<div
  data-transfer-progress="true"
  data-theme-visual={themeId}
  class="p-3.5 space-y-2.5 transition-colors rounded-xl"
  style={themeVisual.containerStyle}
>
  <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
    <div class="flex items-center gap-2 font-bold min-w-0">
      <span
        class="px-2 py-0.5 text-[10px] font-extrabold tracking-wider uppercase whitespace-nowrap rounded-md"
        style={themeVisual.badgeStyle}
      >
        {themeVisual.badge}
      </span>
      <span class="truncate">
        {progress.actionLabel}
        <span class={`font-mono ml-1 ${themeVisual.accentTextClass}`}>
          {progress.processed} / {progress.total}
        </span>
      </span>
    </div>

    <div class="flex flex-wrap items-center gap-2.5 text-[11px] font-mono">
      <span class="opacity-80">Lote {progress.currentBatch}/{progress.totalBatches}</span>
      {#if progress.ratePerSecond > 0}
        <span class="opacity-80">{progress.ratePerSecond} OTs/s</span>
      {/if}
      <span class="opacity-75">Transc.: {formatEta(progress.elapsedSeconds)}</span>
      <span class="opacity-85">Rest.: {formatEta(progress.estimatedRemainingSeconds)}</span>
      <span class={`font-black text-sm ${themeVisual.accentTextClass}`}>{clampedPct}%</span>
    </div>
  </div>

  <!-- PISTA DE PROGRESO TEMATIZADA CON INDICADOR ANIMADO -->
  <div class="relative pt-3 pb-1">
    <!-- Indicador móvil tematizado que viaja sobre la barra -->
    <div
      class="absolute -top-1 z-10 pointer-events-none transition-all duration-300 ease-out -translate-x-1/2"
      style={`left: ${riderLeftCss};`}
    >
      {#if themeId === 'dragon-ball'}
        <!-- Goku sobre la Nube Voladora (Kinto-un) -->
        <div class="jantrar-float drop-shadow-[0_2px_6px_rgba(251,146,60,0.8)]">
          <svg class="w-10 h-7" viewBox="0 0 64 42" fill="none" aria-label="Nube Voladora">
            <!-- Estela de energía Ki -->
            <path d="M2 27 H18" stroke="#FDBA74" stroke-width="2.2" stroke-linecap="round" opacity="0.85"/>
            <path d="M6 31 H16" stroke="#FDE047" stroke-width="1.6" stroke-linecap="round" opacity="0.7"/>
            <!-- Nube Voladora (Kinto-un) -->
            <path
              d="M17 31 C14 31 12 28.5 13 26 C14 23.5 17 22.8 19.5 23.5 C21 20 25.5 19 29 21 C31.5 18 37.5 18.5 39.5 22 C42.5 21 46 22.5 46.5 25.5 C48.5 26 50 28.2 48.5 30.2 C47.3 31.6 44 31.5 41.5 31.3 L22 31.3 C20 31.3 18.2 31 17 31 Z"
              fill="#FACC15"
              stroke="#B45309"
              stroke-width="1.4"
            />
            <!-- Goku silueta/cabeza y gi naranja montado en la nube -->
            <path d="M27 21 L29 14 L36 14 L38 21 Z" fill="#EA580C" stroke="#7C2D12" stroke-width="1"/>
            <circle cx="32.5" cy="11" r="3.8" fill="#FDBA74"/>
            <!-- Cabello puntiagudo característico -->
            <path d="M27.5 10.5 L25 7.5 L29.5 8 L29.5 4 L32.8 7.2 L36 3.5 L35.8 7.8 L39.8 7.2 L37 10.5 Z" fill="#0F172A"/>
          </svg>
        </div>
      {:else if themeId === 'christmas'}
        <!-- Trineo / Gorro Navideño deslizándose -->
        <div class="jantrar-float drop-shadow-[0_2px_6px_rgba(220,38,38,0.65)]">
          <svg class="w-9 h-7" viewBox="0 0 48 36" fill="none" aria-label="Trineo Navideño">
            <path d="M6 27 C14 31 32 31 40 24" stroke="#FACC15" stroke-width="2.2" stroke-linecap="round"/>
            <path d="M11 23 L14 14 L33 16 L37 22 Z" fill="#DC2626" stroke="#7F1D1D" stroke-width="1.2"/>
            <circle cx="22" cy="12" r="4" fill="#FDE68A"/>
            <path d="M17 10 C19 4 27 4 30 9 Z" fill="#C81E2B"/>
            <circle cx="30.5" cy="9" r="2.2" fill="#FFFFFF"/>
            <rect x="17" y="9" width="11" height="2.4" rx="1.2" fill="#FFFFFF"/>
          </svg>
        </div>
      {:else if themeId === 'ladybug'}
        <!-- Catarina Miraculous -->
        <div class="jantrar-float drop-shadow-[0_2px_5px_rgba(225,29,72,0.7)]">
          <svg class="w-7 h-7" viewBox="0 0 32 32" fill="none" aria-label="Miraculous Ladybug">
            <circle cx="16" cy="16" r="11" fill="#DC2626" stroke="#18181B" stroke-width="2"/>
            <path d="M16 5 V27" stroke="#18181B" stroke-width="1.6"/>
            <circle cx="11" cy="12" r="2" fill="#18181B"/>
            <circle cx="21" cy="12.5" r="2" fill="#18181B"/>
            <circle cx="11.5" cy="20" r="2" fill="#18181B"/>
            <circle cx="20.5" cy="20" r="2" fill="#18181B"/>
            <circle cx="16" cy="7" r="3" fill="#18181B"/>
          </svg>
        </div>
      {:else if themeId === 'win98'}
        <!-- Carpeta clásica Windows 98 -->
        <div class="jantrar-float">
          <svg class="w-7 h-6" viewBox="0 0 28 24" fill="none" aria-label="Windows 98">
            <path d="M2 5 H10 L12 8 H26 V21 H2 Z" fill="#FACC15" stroke="#000000" stroke-width="1.5"/>
            <path d="M2 9 H26" stroke="#854D0E" stroke-width="1"/>
          </svg>
        </div>
      {:else if themeId === 'gta-vi'}
        <!-- Deportivo Vice City Dusk -->
        <div class="jantrar-float drop-shadow-[0_0_8px_rgba(255,136,95,0.85)]">
          <svg class="w-9 h-6" viewBox="0 0 48 26" fill="none" aria-label="Vice City">
            <path d="M3 17 H14" stroke="#F76685" stroke-width="2" stroke-linecap="round"/>
            <path d="M12 18 L16 11 L29 10 L39 14 L44 17 L43 20 H12 Z" fill="#FFA948" stroke="#CC46A0" stroke-width="1.4"/>
            <path d="M18 11 L21 13.5 H31 L28 11 Z" fill="#16162C"/>
            <circle cx="18" cy="20" r="3" fill="#16162C" stroke="#FFF1DC" stroke-width="1.2"/>
            <circle cx="37" cy="20" r="3" fill="#16162C" stroke="#FFF1DC" stroke-width="1.2"/>
          </svg>
        </div>
      {:else if themeId === 'gears-eday'}
        <!-- Engranaje Crimson Omen -->
        <div class="jantrar-spin-slow drop-shadow-[0_0_8px_rgba(255,36,36,0.85)]">
          <svg class="w-7 h-7" viewBox="0 0 28 28" fill="none" aria-label="Crimson Omen">
            <circle cx="14" cy="14" r="10.5" fill="#140B0C" stroke="#DC141C" stroke-width="2.6" stroke-dasharray="4 2"/>
            <circle cx="14" cy="14" r="5.5" fill="#990B0F"/>
            <circle cx="12" cy="13" r="1.3" fill="#FF3B30"/>
            <circle cx="16" cy="13" r="1.3" fill="#FF3B30"/>
          </svg>
        </div>
      {:else if themeId === 'multicables'}
        <!-- Señal coaxial MultiCables -->
        <div class="jantrar-float drop-shadow-[0_0_6px_rgba(41,169,225,0.8)]">
          <svg class="w-7 h-6" viewBox="0 0 28 24" fill="none" aria-label="MultiCables">
            <circle cx="14" cy="12" r="9" fill="#1C457E" stroke="#29A9E1" stroke-width="2"/>
            <path d="M9 15 C11 9, 17 9, 19 15" stroke="#E91F27" stroke-width="2.2" stroke-linecap="round"/>
            <circle cx="14" cy="9" r="2" fill="#FFFFFF"/>
          </svg>
        </div>
      {:else if themeId === 'cnb-automate'}
        <!-- Nodo CNB Automate -->
        <div class="jantrar-float drop-shadow-[0_0_6px_rgba(239,86,47,0.8)]">
          <svg class="w-7 h-6" viewBox="0 0 28 24" fill="none" aria-label="CNB Automate">
            <circle cx="14" cy="12" r="8.5" fill="#1E2939" stroke="#EF562F" stroke-width="2"/>
            <path d="M15 6 L10 13 H14.5 L13 18 L18.5 11 H14 Z" fill="#FB923C"/>
          </svg>
        </div>
      {:else}
        <!-- Indicador direccional corporativo -->
        <div
          class="w-6 h-6 rounded-full flex items-center justify-center shadow-md border border-white/60 text-white"
          style={`background-color: ${sanitizeHexColor(accentColor, '#0080FF')};`}
        >
          <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M13 7l5 5m0 0l-5 5m5-5H6"/>
          </svg>
        </div>
      {/if}
    </div>

    <div
      class="w-full h-3.5 overflow-hidden relative rounded-full"
      style={themeVisual.trackStyle}
    >
      <div
        class="h-full transition-all duration-300 ease-out rounded-full"
        style={`width: ${Math.max(4, clampedPct)}%; ${themeVisual.fillStyle}`}
      ></div>
    </div>
  </div>
</div>
{/if}

<style>
  @keyframes jantrarFloat {
    0%, 100% {
      transform: translateY(0px);
    }
    50% {
      transform: translateY(-3px);
    }
  }

  @keyframes jantrarSpinSlow {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .jantrar-float {
    animation: jantrarFloat 1.2s ease-in-out infinite;
  }

  .jantrar-spin-slow {
    animation: jantrarSpinSlow 2.2s linear infinite;
  }
</style>
