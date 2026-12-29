<script lang="ts">
  import { fly, fade } from 'svelte/transition';
  import { appSession } from '../state/appSession.svelte';

  function getIconToneClasses(type: 'error' | 'success' | 'warning' | 'info', isDark: boolean): string {
    switch (type) {
      case 'error':
        return isDark ? 'bg-rose-500/15 text-rose-400' : 'bg-rose-500/15 text-rose-600';
      case 'success':
        return isDark ? 'bg-emerald-500/15 text-emerald-400' : 'bg-emerald-500/15 text-emerald-600';
      case 'warning':
        return isDark ? 'bg-amber-500/15 text-amber-400' : 'bg-amber-500/15 text-amber-600';
      default:
        return isDark ? 'bg-sky-500/15 text-sky-400' : 'bg-sky-500/15 text-sky-600';
    }
  }
</script>

<div
  class={`fixed inset-x-3 sm:inset-x-auto sm:right-5 bottom-4 sm:bottom-5 z-[9999] flex flex-col-reverse gap-2.5 max-w-[400px] sm:w-[372px] mx-auto sm:mx-0 pointer-events-none transition-opacity duration-150 ${
    appSession.isAlertsBellOpen ? 'opacity-0 pointer-events-none sm:opacity-100' : ''
  }`}
  aria-live="assertive"
>
  {#each appSession.notifications as notif (notif.id)}
    <div
      in:fly={{ y: 8, duration: 200 }}
      out:fade={{ duration: 150 }}
      class={`pointer-events-auto rounded-2xl px-3.5 py-3 border transition-colors duration-200 ${
        appSession.isDarkMode
          ? 'bg-[#0d1424] border-slate-700/80 text-slate-100 shadow-[0_14px_34px_-10px_rgba(0,0,0,0.6),0_4px_12px_-4px_rgba(0,0,0,0.35)]'
          : 'bg-white border-slate-200 text-slate-900 shadow-[0_14px_30px_-10px_rgba(15,23,42,0.16),0_4px_10px_-4px_rgba(15,23,42,0.08)]'
      }`}
      role="alert"
    >
      <div class="flex items-start gap-3">
        <div
          class={`w-7 h-7 rounded-full flex items-center justify-center flex-shrink-0 mt-0.5 ${getIconToneClasses(notif.type, appSession.isDarkMode)}`}
          aria-hidden="true"
        >
          {#if notif.type === 'error'}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
              <circle cx="12" cy="12" r="9" />
              <path stroke-linecap="round" stroke-linejoin="round" d="M12 8v4.5m0 3.25h.01" />
            </svg>
          {:else if notif.type === 'success'}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" stroke-width="2.2" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
            </svg>
          {:else if notif.type === 'warning'}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" d="M12 9v4m0 3.5h.01M10.29 3.86L1.82 18a2 2 0 001.71 3h16.94a2 2 0 001.71-3L13.71 3.86a2 2 0 00-3.42 0z" />
            </svg>
          {:else}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
              <circle cx="12" cy="12" r="9" />
              <path stroke-linecap="round" stroke-linejoin="round" d="M12 16v-4m0-3.5h.01" />
            </svg>
          {/if}
        </div>

        <div class="flex-1 min-w-0">
          {#if notif.title}
            <div class={`text-[13px] font-semibold leading-snug tracking-[-0.01em] ${
              appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'
            }`}>
              {notif.title}
            </div>
            <p class={`mt-0.5 text-xs leading-relaxed break-words ${
              appSession.isDarkMode ? 'text-slate-300' : 'text-slate-600'
            }`}>
              {notif.message}
            </p>
          {:else}
            <p class={`pt-0.5 text-[13px] font-medium leading-snug break-words ${
              appSession.isDarkMode ? 'text-slate-100' : 'text-slate-800'
            }`}>
              {notif.message}
            </p>
          {/if}
        </div>

        <button
          type="button"
          onclick={() => appSession.dismissNotification(notif.id)}
          class={`w-6 h-6 -mr-1 -mt-0.5 rounded-full flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${
            appSession.isDarkMode
              ? 'text-slate-400 hover:text-slate-100 hover:bg-slate-800'
              : 'text-slate-400 hover:text-slate-700 hover:bg-slate-100'
          }`}
          aria-label="Cerrar notificación"
        >
          <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
          </svg>
        </button>
      </div>
    </div>
  {/each}
</div>
