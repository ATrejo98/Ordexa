<script lang="ts">
  import { sanitizeHexColor } from '../filterUtils';
  import { appSession } from '../state/appSession.svelte';
</script>

{#if appSession.isLogoutModalOpen && appSession.currentUser}
  <div
    class="fixed inset-0 z-[9998] flex items-center justify-center p-4 bg-black/70 backdrop-blur-xs"
    role="dialog"
    aria-modal="true"
    aria-labelledby="logout-modal-title"
  >
    <button
      type="button"
      aria-label="Cerrar ventana de cierre de sesión"
      class="fixed inset-0 bg-transparent border-0 cursor-default"
      onclick={appSession.closeLogoutModal}
    ></button>

    <div
      data-logout-modal="true"
      class="relative z-10 w-full max-w-md rounded-2xl shadow-2xl overflow-hidden transition-all"
      style={appSession.logoutThemeCfg.panelStyle}
    >
      <div
        data-logout-banner="true"
        class="relative px-5 py-3.5 flex items-center justify-between gap-3 overflow-hidden"
        style={appSession.logoutThemeCfg.bannerStyle}
      >
        {#if appSession.activeThemeId === 'christmas'}
          <div class="jantrar-header-snow opacity-70" aria-hidden="true">
            <svg class="jantrar-header-flake" style="left:12%; width:10px; height:10px; animation-duration:9s;" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2.2"><path d="M12 2v20M2 12h20M4.93 4.93l14.14 14.14M19.07 4.93L4.93 19.07" /></svg>
            <svg class="jantrar-header-flake" style="left:48%; width:9px; height:9px; animation-duration:11s; animation-delay:-3s;" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2.2"><path d="M12 2v20M2 12h20M4.93 4.93l14.14 14.14M19.07 4.93L4.93 19.07" /></svg>
            <svg class="jantrar-header-flake" style="left:82%; width:11px; height:11px; animation-duration:10s; animation-delay:-1s;" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2.2"><path d="M12 2v20M2 12h20M4.93 4.93l14.14 14.14M19.07 4.93L4.93 19.07" /></svg>
          </div>
        {:else if appSession.activeThemeId === 'gears-eday'}
          <svg class="absolute inset-0 w-full h-full pointer-events-none opacity-65" viewBox="0 0 420 56" preserveAspectRatio="none" fill="none" aria-hidden="true">
            <path d="M230 56 L265 32 L300 40 L345 14 L388 24 L420 4" stroke="#FF2424" stroke-width="1.3" />
            <path d="M265 32 L252 0 M345 14 L362 56" stroke="#DC141C" stroke-width="1.1" />
          </svg>
        {:else if appSession.activeThemeId === 'dragon-ball'}
          <svg class="absolute right-10 top-1/2 -translate-y-1/2 w-12 h-12 pointer-events-none opacity-40" viewBox="0 0 44 44" fill="none" aria-hidden="true">
            <circle cx="22" cy="22" r="19" fill="#F97316" stroke="#FDE047" stroke-width="1.5" />
            <circle cx="16" cy="17" r="2.2" fill="#DC2626" />
            <circle cx="26" cy="15" r="2.2" fill="#DC2626" />
            <circle cx="18" cy="27" r="2.2" fill="#DC2626" />
            <circle cx="28" cy="26" r="2.2" fill="#DC2626" />
          </svg>
        {/if}

        <div class="relative z-10 flex items-center gap-2 min-w-0">
          <span class="text-[10px] font-extrabold uppercase tracking-wider px-2 py-0.5 rounded border border-white/30 bg-black/20 whitespace-nowrap">
            {appSession.logoutThemeCfg.badge}
          </span>
        </div>

        <button
          type="button"
          data-logout-close="true"
          onclick={appSession.closeLogoutModal}
          disabled={appSession.isLoggingOut}
          aria-label="Cancelar cierre de sesión"
          class="relative z-10 w-6 h-6 rounded flex items-center justify-center text-xs font-bold bg-black/20 hover:bg-black/35 cursor-pointer disabled:opacity-50 flex-shrink-0"
        >
          ✕
        </button>
      </div>

      <div class="p-5 space-y-4">
        <div class="flex items-start gap-3.5">
          <div
            class="w-11 h-11 rounded-full flex items-center justify-center font-extrabold text-sm flex-shrink-0 shadow-sm text-white"
            style={`background-color: ${sanitizeHexColor(appSession.currentUser.role_color_hex || appSession.activeThemeMeta.accentColor, '#0080FF')}; color: #ffffff;`}
          >
            {(appSession.currentUser.full_name || 'U')
              .split(' ')
              .slice(0, 2)
              .map((p) => p[0] || '')
              .join('')
              .toUpperCase()}
          </div>
          <div class="min-w-0 flex-1 space-y-1">
            <h3 id="logout-modal-title" class="text-sm font-extrabold tracking-tight leading-snug">
              {appSession.logoutThemeCfg.title}
            </h3>
            <p class={`text-xs leading-relaxed ${appSession.logoutThemeCfg.mutedClass}`}>
              {appSession.logoutThemeCfg.subtitle}
            </p>
          </div>
        </div>

        <div class="rounded-xl p-3 text-xs space-y-1" style={appSession.logoutThemeCfg.subPanelStyle}>
          <div class="font-bold truncate">
            {appSession.currentUser.full_name}
            <span class="font-mono font-normal opacity-80">(@{appSession.currentUser.username})</span>
          </div>
          <div class="text-[11px] opacity-85 leading-relaxed">
            {appSession.logoutThemeCfg.hint}
          </div>
        </div>

        <div class="flex items-center justify-end gap-2.5 pt-1">
          <button
            type="button"
            data-logout-cancel="true"
            onclick={appSession.closeLogoutModal}
            disabled={appSession.isLoggingOut}
            class="px-4 py-2 rounded-xl text-xs font-semibold cursor-pointer transition hover:opacity-90 disabled:opacity-50"
            style={appSession.logoutThemeCfg.cancelStyle}
          >
            Permanecer conectado
          </button>

          <button
            type="button"
            data-logout-confirm="true"
            onclick={appSession.confirmLogout}
            disabled={appSession.isLoggingOut}
            class="px-4 py-2 rounded-xl text-xs font-bold cursor-pointer transition shadow-sm hover:opacity-95 active:scale-[0.98] disabled:opacity-75 flex items-center gap-2"
            style={appSession.logoutThemeCfg.confirmStyle}
          >
            {#if appSession.isLoggingOut}
              <svg class="w-3.5 h-3.5 animate-spin flex-shrink-0" fill="none" viewBox="0 0 24 24">
                <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="3"></circle>
                <path class="opacity-85" fill="currentColor" d="M4 12a8 8 0 018-8v3a5 5 0 00-5 5H4z"></path>
              </svg>
              <span>Cerrando sesión...</span>
            {:else}
              <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17 16l4-4m0 0l-4-4m4 4H7m6 4v1a3 3 0 01-3 3H6a3 3 0 01-3-3V7a3 3 0 013-3h4a3 3 0 013 3v1" />
              </svg>
              <span>{appSession.logoutThemeCfg.confirmLabel}</span>
            {/if}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}
